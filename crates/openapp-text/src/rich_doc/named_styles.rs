//! Named-style definitions and identities owned by the native document.
use super::*;
mod adoption;
mod document_defaults;
pub use document_defaults::{
    DocAmbientDefaults, DocDefaultsOrigin, DocParagraphDefaults, DocParagraphDefaultsBinding,
};
pub(super) mod relations;
mod tables;
pub(super) use adoption::StyleAdoption;
pub use relations::{DocCharacterStyleRelations, DocParagraphStyleRelations, DocStyleCombination};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Weak};
pub use tables::{
    DocTableStyle, DocTableStyleLook, DocTableStyleRegion, DocTableStyleRule, DocTableStyleText,
    TableStyleBinding, TableStyleId,
};

#[derive(Debug)]
struct StyleScope;
#[derive(Clone, Copy)]
enum StyleGraphRoot<'a> {
    Paragraph(&'a ParagraphStyleId),
    Character(&'a CharacterStyleId),
}
type GraphMapping = (
    BTreeMap<u64, ParagraphStyleId>,
    BTreeMap<u64, CharacterStyleId>,
);

#[derive(Debug, Clone)]
struct ScopedStyleId {
    scope: Weak<StyleScope>,
    key: u64,
    // A fresh immutable identity per creation, including diverged/rejected drafts.
    // It retains no model, definition or history.
    allocation: Arc<()>,
}
impl PartialEq for ScopedStyleId {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && self.scope.ptr_eq(&other.scope)
            && Arc::ptr_eq(&self.allocation, &other.allocation)
    }
}
impl Eq for ScopedStyleId {}
impl Hash for ScopedStyleId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.scope.as_ptr().hash(state);
        self.key.hash(state);
        Arc::as_ptr(&self.allocation).hash(state);
    }
}

/// Opaque paragraph-style identity scoped to its native document lineage.
/// Cloning an ID retains neither the document nor its style definition.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ParagraphStyleId(ScopedStyleId);

/// Opaque character-style identity, distinct from a paragraph-style identity.
/// Foreign-document IDs never resolve by numeric coincidence.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CharacterStyleId(ScopedStyleId);

/// Owned immutable character defaults, portable independently of the model lifetime.
/// Read access cannot mutate a bank or redirect an existing run to a same-name style.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterStyleBinding {
    id: CharacterStyleId,
    definition: Arc<DocCharacterStyle>,
    graph: Option<Arc<StyleStore>>,
}
impl CharacterStyleBinding {
    /// Original native identity, including its allocation token.
    pub fn id(&self) -> &CharacterStyleId {
        &self.id
    }
    /// Immutable defaults captured at this binding's revision.
    pub fn definition(&self) -> &DocCharacterStyle {
        &self.definition
    }
}

/// Owned paragraph and character defaults for one named paragraph style.
/// Definition names are labels; distinct stable definitions may share a name.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DocParagraphStyle {
    /// Nonempty name, trimmed at the native mutation boundary.
    pub name: String,
    /// Paragraph defaults; direct paragraph formatting layers above these.
    pub paragraph: ParagraphProps,
    /// Owned native tab ruler below direct paragraph tab formatting.
    pub tab_stops: crate::ParagraphTabs,
    /// Character defaults below a named character style and direct formatting.
    pub character: RichStyle,
}

impl DocParagraphStyle {
    /// A paragraph style named `name` with default paragraph properties, ordinary tabs and no character attributes.
    pub fn new(name: String) -> Self {
        Self {
            name,
            paragraph: ParagraphProps::default(),
            tab_stops: crate::ParagraphTabs::default(),
            character: RichStyle::default(),
        }
    }

    /// This value with [`Self::paragraph`] set to `paragraph`.
    #[must_use]
    pub fn with_paragraph(mut self, paragraph: ParagraphProps) -> Self {
        self.paragraph = paragraph;
        self
    }

    /// This value with [`Self::tab_stops`] set to `tab_stops`.
    #[must_use]
    pub fn with_tab_stops(mut self, tab_stops: crate::ParagraphTabs) -> Self {
        self.tab_stops = tab_stops;
        self
    }

    /// This value with [`Self::character`] set to `character`.
    #[must_use]
    pub fn with_character(mut self, character: RichStyle) -> Self {
        self.character = character;
        self
    }
}

/// Owned character defaults for one named character style.
/// Its owned name and character attributes supply inherited defaults; direct run formatting remains
/// a separate layer.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DocCharacterStyle {
    /// Nonempty name, trimmed at the native mutation boundary.
    pub name: String,
    /// Character attributes below direct formatting.
    pub character: RichStyle,
}

impl DocCharacterStyle {
    /// A character style named `name` with no character attributes.
    pub fn new(name: String) -> Self {
        Self {
            name,
            character: RichStyle::default(),
        }
    }

    /// This value with [`Self::character`] set to `character`.
    #[must_use]
    pub fn with_character(mut self, character: RichStyle) -> Self {
        self.character = character;
        self
    }
}

/// A refused native style edit leaves definitions and the revision unchanged.
/// Unknown definitions, invalid properties, live references and busy input are refused before
/// publishing a partial style change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocStyleError {
    /// The trimmed definition name is empty.
    InvalidName,
    /// A numeric style property is nonfinite or outside its valid domain.
    InvalidDefinition,
    /// The identity is foreign, deleted, or absent from this document snapshot.
    UnknownStyle,
    /// A parent-style edge would introduce an inheritance cycle.
    Cycle,
    /// The addressed range is deleted, clamped or crosses native stories.
    InvalidSelection,
    /// Finish native composition or pointer input before this command.
    InputBusy,
    /// A current body, cell or region paragraph/run still references this definition.
    InUse,
}

impl std::fmt::Display for DocStyleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidName => "the style name is empty",
            Self::InvalidDefinition => "a style property is nonfinite or out of range",
            Self::UnknownStyle => "the style is not defined in this document",
            Self::Cycle => "the parent style would form an inheritance cycle",
            Self::InvalidSelection => "the selection is deleted, clamped or crosses stories",
            Self::InputBusy => "finish composition or pointer input first",
            Self::InUse => "the style is still referenced by the document",
        })
    }
}

impl std::error::Error for DocStyleError {}

#[derive(Debug, Clone)]
pub(super) struct StyleStore {
    scope: Arc<StyleScope>,
    paragraph_defaults: Option<DocParagraphDefaultsBinding>,
    next_id: u64,
    paragraphs: BTreeMap<u64, (ParagraphStyleId, Arc<DocParagraphStyle>)>,
    characters: BTreeMap<u64, (CharacterStyleId, Arc<DocCharacterStyle>)>,
    tables: BTreeMap<u64, (TableStyleId, Arc<DocTableStyle>)>,
    paragraph_origins: Vec<(ParagraphStyleId, ParagraphStyleId)>,
    character_origins: Vec<(CharacterStyleId, CharacterStyleId)>,
    table_origins: Vec<(TableStyleId, DocTableStyle, TableStyleId)>,
    paragraph_relations: BTreeMap<u64, DocParagraphStyleRelations>,
    character_relations: BTreeMap<u64, DocCharacterStyleRelations>,
}
impl Default for StyleStore {
    fn default() -> Self {
        Self {
            scope: Arc::new(StyleScope),
            paragraph_defaults: None,
            next_id: 0,
            paragraphs: BTreeMap::new(),
            characters: BTreeMap::new(),
            tables: BTreeMap::new(),
            paragraph_relations: BTreeMap::new(),
            character_relations: BTreeMap::new(),
            paragraph_origins: Vec::new(),
            character_origins: Vec::new(),
            table_origins: Vec::new(),
        }
    }
}
impl StyleStore {
    fn mint(&mut self) -> ScopedStyleId {
        let key = self.next_id;
        self.next_id = key
            .checked_add(1)
            .expect("document style identities exhausted");
        ScopedStyleId {
            scope: Arc::downgrade(&self.scope),
            key,
            allocation: Arc::new(()),
        }
    }
    fn owns(&self, id: &ScopedStyleId) -> bool {
        id.scope.ptr_eq(&Arc::downgrade(&self.scope))
    }
    pub(super) fn restore_from(&mut self, snapshot: &Self) {
        let high_water = self.next_id.max(snapshot.next_id);
        *self = snapshot.clone();
        self.next_id = high_water;
    }
}

fn normalized_name(name: &str) -> Result<String, DocStyleError> {
    let name = name.trim();
    if name.is_empty() {
        Err(DocStyleError::InvalidName)
    } else {
        Ok(name.to_owned())
    }
}
fn valid_character(style: &RichStyle) -> bool {
    style.named_style.is_none()
        && style.default_context.is_none()
        && style
            .font_size
            .is_none_or(|size| size.is_finite() && size > 0.0)
        && style.kerning.is_none_or(crate::KerningPolicy::valid)
}
fn normalized_paragraph(mut value: DocParagraphStyle) -> Result<DocParagraphStyle, DocStyleError> {
    value.name = normalized_name(&value.name)?;
    if !valid_character(&value.character) {
        return Err(DocStyleError::InvalidDefinition);
    }
    value.paragraph = normalized_paragraph_properties(value.paragraph)?;
    Ok(value)
}
fn normalized_character(mut value: DocCharacterStyle) -> Result<DocCharacterStyle, DocStyleError> {
    value.name = normalized_name(&value.name)?;
    if !valid_character(&value.character) {
        return Err(DocStyleError::InvalidDefinition);
    }
    Ok(value)
}

impl RichDocModel {
    /// Read one native definition. Foreign, removed and absent IDs return None.
    pub fn paragraph_style(&self, id: &ParagraphStyleId) -> Option<&DocParagraphStyle> {
        if !self.styles.owns(&id.0) {
            return None;
        }
        let (registered, value) = self.styles.paragraphs.get(&id.0.key)?;
        (registered == id).then_some(value.as_ref())
    }
    /// Read one native character definition without exposing mutable bank access.
    pub fn character_style(&self, id: &CharacterStyleId) -> Option<&DocCharacterStyle> {
        if !self.styles.owns(&id.0) {
            return None;
        }
        let (registered, value) = self.styles.characters.get(&id.0.key)?;
        (registered == id).then_some(value.as_ref())
    }
    /// Iterate paragraph definitions in stable allocation order at this revision.
    pub fn paragraph_styles(&self) -> impl Iterator<Item = (ParagraphStyleId, &DocParagraphStyle)> {
        self.styles
            .paragraphs
            .values()
            .map(|(id, value)| (id.clone(), value.as_ref()))
    }
    /// Iterate character definitions in stable allocation order at this revision.
    pub fn character_styles(&self) -> impl Iterator<Item = (CharacterStyleId, &DocCharacterStyle)> {
        self.styles
            .characters
            .values()
            .map(|(id, value)| (id.clone(), value.as_ref()))
    }
    /// Create a stable paragraph definition through the native document revision.
    pub fn create_paragraph_style(
        &mut self,
        value: DocParagraphStyle,
    ) -> Result<ParagraphStyleId, DocStyleError> {
        let mut value = normalized_paragraph(value)?;
        self.lists.props(&mut value.paragraph);
        let id = ParagraphStyleId(self.styles.mint());
        self.styles
            .paragraphs
            .insert(id.0.key, (id.clone(), Arc::new(value)));
        self.version += 1;
        Ok(id)
    }
    /// Replace one definition atomically. A same-value update is version-silent.
    pub fn update_paragraph_style(
        &mut self,
        id: &ParagraphStyleId,
        value: DocParagraphStyle,
    ) -> Result<bool, DocStyleError> {
        if self.paragraph_style(id).is_none() {
            return Err(DocStyleError::UnknownStyle);
        }
        let mut value = normalized_paragraph(value)?;
        self.lists.props(&mut value.paragraph);
        if self.paragraph_style(id) == Some(&value) {
            return Ok(false);
        }
        self.styles
            .paragraphs
            .insert(id.0.key, (id.clone(), Arc::new(value)));
        self.version += 1;
        self.refresh_all_style_references();
        Ok(true)
    }
    /// Remove an unbound paragraph definition. Unknown IDs are typed refusals.
    pub fn remove_paragraph_style(&mut self, id: &ParagraphStyleId) -> Result<(), DocStyleError> {
        if self.paragraph_style(id).is_none() {
            return Err(DocStyleError::UnknownStyle);
        }
        if self.has_paragraph_references(id) || self.styles.has_paragraph_edges(id) {
            return Err(DocStyleError::InUse);
        }
        self.styles.paragraphs.remove(&id.0.key);
        self.styles.paragraph_relations.remove(&id.0.key);
        self.styles
            .paragraph_origins
            .retain(|(_, target)| target != id);
        self.version += 1;
        Ok(())
    }
    /// Create one stable named character definition; same names may coexist.
    pub fn create_character_style(
        &mut self,
        value: DocCharacterStyle,
    ) -> Result<CharacterStyleId, DocStyleError> {
        let value = normalized_character(value)?;
        let id = CharacterStyleId(self.styles.mint());
        self.styles
            .characters
            .insert(id.0.key, (id.clone(), Arc::new(value)));
        self.version += 1;
        Ok(id)
    }
    /// Replace character defaults under the existing stable identity.
    pub fn update_character_style(
        &mut self,
        id: &CharacterStyleId,
        value: DocCharacterStyle,
    ) -> Result<bool, DocStyleError> {
        if self.character_style(id).is_none() {
            return Err(DocStyleError::UnknownStyle);
        }
        let value = normalized_character(value)?;
        if self.character_style(id) == Some(&value) {
            return Ok(false);
        }
        self.styles
            .characters
            .insert(id.0.key, (id.clone(), Arc::new(value)));
        self.version += 1;
        self.refresh_all_style_references();
        Ok(true)
    }
    /// Remove an unbound character definition through the same document revision.
    pub fn remove_character_style(&mut self, id: &CharacterStyleId) -> Result<(), DocStyleError> {
        if self.character_style(id).is_none() {
            return Err(DocStyleError::UnknownStyle);
        }
        if self.has_character_references(id) || self.styles.has_character_edges(id) {
            return Err(DocStyleError::InUse);
        }
        self.styles.characters.remove(&id.0.key);
        self.styles.character_relations.remove(&id.0.key);
        self.styles
            .character_origins
            .retain(|(_, target)| target != id);
        self.version += 1;
        Ok(())
    }
}

impl RichDocModel {
    /// Validate a live native identity and capture its immutable current defaults.
    pub fn character_style_binding(
        &self,
        id: &CharacterStyleId,
    ) -> Result<CharacterStyleBinding, DocStyleError> {
        self.character_style(id)
            .ok_or(DocStyleError::UnknownStyle)?;
        Ok(self.styles.character_binding(id))
    }
    /// Bind selected native body/cell characters, retaining direct values and objects.
    /// Collapsed selections are version-silent. `None` removes only the binding.
    pub fn bind_character_style(
        &mut self,
        selection: DocSelection,
        id: Option<&CharacterStyleId>,
    ) -> Result<bool, DocStyleError> {
        let binding = id.map(|id| self.character_style_binding(id)).transpose()?;
        story_edit::formatting::map_character(self, selection, &|style| {
            let mut value = style.clone();
            value.named_style = binding.clone();
            value
        })
        .ok_or(DocStyleError::InvalidSelection)
    }
    /// Clear only direct run values and provenance, keeping named defaults.
    pub fn clear_character_direct(
        &mut self,
        selection: DocSelection,
    ) -> Result<bool, DocStyleError> {
        story_edit::formatting::map_character(self, selection, &|style| RichStyle {
            named_style: style.named_style.clone(),
            ..RichStyle::plain()
        })
        .ok_or(DocStyleError::InvalidSelection)
    }
}

openapp_geo::memo_eq_fields!(CharacterStyleBinding {
    id,
    definition,
    graph
});

impl RichDocModel {
    fn has_character_references(&self, id: &CharacterStyleId) -> bool {
        let text_has = |text: &StyledString| {
            text.current_styles()
                .any(|s| s.named_style.as_ref().is_some_and(|b| b.id() == id))
        };
        self.blocks.iter().any(|block| match block {
            DocBlock::Paragraph(p) => text_has(&p.text),
            DocBlock::Table(t) => t
                .grid
                .occupied_cells()
                .iter()
                .any(|(_, c)| c.paras.iter().any(|p| text_has(&p.text))),
            _ => false,
        }) || self.region_has_character_references(id)
    }
    fn refresh_character_references(
        &mut self,
        id: &CharacterStyleId,
        binding: Option<&CharacterStyleBinding>,
    ) {
        let map = |style: &RichStyle| {
            let mut new = style.clone();
            if style.named_style.as_ref().is_some_and(|b| b.id() == id) {
                new.named_style = binding.cloned();
            }
            new
        };
        self.refresh_run_styles(&map);
    }
    pub(in crate::rich_doc) fn refresh_run_styles(
        &mut self,
        map: &impl Fn(&RichStyle) -> RichStyle,
    ) {
        for index in 0..self.blocks.len() {
            if self.blocks[index].as_paragraph().is_some() {
                if self.para_mut(index).text.edit().map_current_styles(&map) {
                    self.touch(index);
                }
            } else if let Some(table) = self.blocks[index].as_table() {
                let cells = table.grid.occupied_cells();
                for (addr, mut cell) in cells {
                    let mut changed = false;
                    for p in &mut cell.paras {
                        changed |= p.text.map_current_styles(&map);
                    }
                    if changed {
                        self.write_cell(index, addr, cell, CellAnchorWrite::PreservePositions);
                    }
                }
            }
        }
        self.refresh_region_character_references(&map);
    }
}

/// Owned immutable paragraph and character defaults for one native paragraph.
/// The snapshot remains usable after the model or bank revision is retired.
#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphStyleBinding {
    id: ParagraphStyleId,
    definition: Arc<DocParagraphStyle>,
    graph: Option<Arc<StyleStore>>,
}
impl ParagraphStyleBinding {
    /// Original scoped style identity, including its allocation token.
    pub fn id(&self) -> &ParagraphStyleId {
        &self.id
    }
    /// Immutable defaults captured at this binding's revision.
    pub fn definition(&self) -> &DocParagraphStyle {
        &self.definition
    }
}
openapp_geo::memo_eq_fields!(ParagraphStyleBinding {
    id,
    definition,
    graph
});

impl RichDocModel {
    /// Capture one current immutable paragraph definition from this native bank.
    pub fn paragraph_style_binding(
        &self,
        id: &ParagraphStyleId,
    ) -> Result<ParagraphStyleBinding, DocStyleError> {
        self.paragraph_style(id)
            .ok_or(DocStyleError::UnknownStyle)?;
        Ok(self.styles.paragraph_binding(id))
    }
    /// Bind all touched native body/cell paragraphs, including a collapsed text caret.
    /// Stored direct values remain independent; foreign/deleted/cross-story targets refuse.
    pub fn bind_paragraph_style(
        &mut self,
        selection: DocSelection,
        id: Option<&ParagraphStyleId>,
    ) -> Result<bool, DocStyleError> {
        let binding = id.map(|id| self.paragraph_style_binding(id)).transpose()?;
        story_edit::formatting::map_paragraph(self, selection, &|props, formatting| {
            let mut formatting = formatting.clone();
            formatting.named_style = binding.clone();
            (props, formatting)
        })
        .ok_or(DocStyleError::InvalidSelection)
    }
    /// Restore inheritance for selected native properties, retaining all other
    /// raw values, tab source, named binding and original story identities.
    pub fn clear_paragraph_overrides(
        &mut self,
        selection: DocSelection,
        fields: ParagraphStyleFields,
    ) -> Result<bool, DocStyleError> {
        story_edit::formatting::map_paragraph(self, selection, &|mut props, formatting| {
            let mut formatting = formatting.clone();
            formatting.clear_overrides(&mut props, fields);
            (props, formatting)
        })
        .ok_or(DocStyleError::InvalidSelection)
    }
    /// Resume named paragraph defaults by clearing raw properties and direct intent.
    pub fn clear_paragraph_direct(
        &mut self,
        selection: DocSelection,
    ) -> Result<bool, DocStyleError> {
        story_edit::formatting::map_paragraph(self, selection, &|_, formatting| {
            (
                ParagraphProps::default(),
                ParagraphFormatting {
                    table_context: formatting.table_context.clone(),
                    named_style: formatting.named_style.clone(),
                    document_defaults: formatting.document_defaults.clone(),
                    direct: ParagraphStyleFields::EMPTY,
                    tab_stops: None,
                },
            )
        })
        .ok_or(DocStyleError::InvalidSelection)
    }
    fn has_paragraph_references(&self, id: &ParagraphStyleId) -> bool {
        let uses = |f: &ParagraphFormatting| f.named_style.as_ref().is_some_and(|b| b.id() == id);
        self.blocks.iter().any(|block| match block {
            DocBlock::Paragraph(p) => uses(&p.formatting),
            DocBlock::Table(t) => t
                .grid
                .occupied_cells()
                .iter()
                .any(|(_, cell)| cell.paras.iter().any(|p| uses(&p.formatting))),
            _ => false,
        }) || self.region_has_paragraph_references(id)
    }
    fn refresh_paragraph_references(
        &mut self,
        id: &ParagraphStyleId,
        binding: &ParagraphStyleBinding,
    ) {
        let map = |f: &mut ParagraphFormatting| {
            if !f.named_style.as_ref().is_some_and(|b| b.id() == id) {
                return false;
            }
            if f.named_style
                .as_ref()
                .is_some_and(|old| openapp_geo::MemoEq::memo_eq(old, binding))
            {
                return false;
            }
            f.named_style = Some(binding.clone());
            true
        };
        self.refresh_paragraph_formatting(&map);
    }
}

mod family;
pub use family::{
    DocCharacterFamilyRelations, DocCharacterStyleRef, DocParagraphFamilyRelations,
    DocParagraphStyleRef, DocStyleFamilyPlan, DocStyleFamilyResult,
};

fn normalized_paragraph_properties(p: ParagraphProps) -> Result<ParagraphProps, DocStyleError> {
    p.admitted(super::ParagraphAdmission::NamedDefinition)
}

impl RichDocModel {
    fn refresh_paragraph_formatting(&mut self, map: &impl Fn(&mut ParagraphFormatting) -> bool) {
        for index in 0..self.blocks.len() {
            if self.blocks[index].as_paragraph().is_some() {
                if map(&mut self.para_mut(index).formatting) {
                    self.touch(index);
                }
            } else if let Some(table) = self.blocks[index].as_table() {
                for (addr, mut cell) in table.grid.occupied_cells() {
                    let mut changed = false;
                    for p in &mut cell.paras {
                        changed |= map(&mut p.formatting);
                    }
                    if changed {
                        self.write_cell(index, addr, cell, CellAnchorWrite::PreservePositions);
                    }
                }
            }
        }
        self.refresh_region_paragraph_references(map);
    }
}
