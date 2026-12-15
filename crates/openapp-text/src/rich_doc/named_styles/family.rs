//! Closed style-family plans over the existing scoped bank and graph validators.
use super::*;
use openapp_geo::MemoEq as _;
/// A paragraph identity owned by the receiving document or created by this plan.
/// Created indices address staged creations rather than persisted IDs. Existing
/// scoped identities are validated before any part of the family is published.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocParagraphStyleRef {
    /// Existing scoped native identity.
    Existing(ParagraphStyleId),
    /// Zero-based index in this plan's paragraph creations.
    Created(usize),
}
/// A character identity owned by the receiving document or created by this plan.
/// The typed creation index cannot name a paragraph. Foreign or missing existing
/// identities refuse the complete plan before native source publication.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocCharacterStyleRef {
    /// Existing scoped native identity.
    Existing(CharacterStyleId),
    /// Zero-based index in this plan's character creations.
    Created(usize),
}
/// Paragraph relations resolved after every staged family identity exists.
/// Final parents must be acyclic; links associate character definitions without
/// implicitly applying them, while successor cycles retain their native meaning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocParagraphFamilyRelations {
    /// Same-kind parent; the final graph must be acyclic.
    pub parent: Option<DocParagraphStyleRef>,
    /// Linked association, without automatic application or reverse edges.
    pub linked: Option<DocCharacterStyleRef>,
    /// End-of-paragraph Enter successor; successor cycles are permitted.
    pub successor: Option<DocParagraphStyleRef>,
    /// Explicit neutral paragraph defaults and independent component intent.
    pub paragraph_fields: crate::ParagraphStyleFields,
    /// Own the definition's complete or additive tagged tab source.
    pub own_tabs: bool,
    /// Native named-layer combination policy selected by the caller.
    pub combination: DocStyleCombination,
}

impl DocParagraphFamilyRelations {
    /// This value with [`Self::parent`] set to `parent`.
    #[must_use]
    pub fn with_parent(mut self, parent: Option<DocParagraphStyleRef>) -> Self {
        self.parent = parent;
        self
    }

    /// This value with [`Self::linked`] set to `linked`.
    #[must_use]
    pub fn with_linked(mut self, linked: Option<DocCharacterStyleRef>) -> Self {
        self.linked = linked;
        self
    }

    /// This value with [`Self::successor`] set to `successor`.
    #[must_use]
    pub fn with_successor(mut self, successor: Option<DocParagraphStyleRef>) -> Self {
        self.successor = successor;
        self
    }

    /// This value with [`Self::paragraph_fields`] set to `paragraph_fields`.
    #[must_use]
    pub fn with_paragraph_fields(mut self, paragraph_fields: crate::ParagraphStyleFields) -> Self {
        self.paragraph_fields = paragraph_fields;
        self
    }

    /// This value with [`Self::own_tabs`] set to `own_tabs`.
    #[must_use]
    pub fn with_own_tabs(mut self, own_tabs: bool) -> Self {
        self.own_tabs = own_tabs;
        self
    }

    /// This value with [`Self::combination`] set to `combination`.
    #[must_use]
    pub fn with_combination(mut self, combination: DocStyleCombination) -> Self {
        self.combination = combination;
        self
    }
}
/// Character relations validated in the complete final native family graph.
/// Same-kind parent edges must be acyclic. A linked paragraph remains an authored
/// association rather than an inferred reverse edge or application UI policy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocCharacterFamilyRelations {
    /// Same-kind parent; parent cycles refuse the complete plan.
    pub parent: Option<DocCharacterStyleRef>,
    /// Paragraph association; no partner is automatically applied.
    pub linked: Option<DocParagraphStyleRef>,
    /// Native named-layer combination selected by the caller.
    pub combination: DocStyleCombination,
}

impl DocCharacterFamilyRelations {
    /// This value with [`Self::parent`] set to `parent`.
    #[must_use]
    pub fn with_parent(mut self, parent: Option<DocCharacterStyleRef>) -> Self {
        self.parent = parent;
        self
    }

    /// This value with [`Self::linked`] set to `linked`.
    #[must_use]
    pub fn with_linked(mut self, linked: Option<DocParagraphStyleRef>) -> Self {
        self.linked = linked;
        self
    }

    /// This value with [`Self::combination`] set to `combination`.
    #[must_use]
    pub fn with_combination(mut self, combination: DocStyleCombination) -> Self {
        self.combination = combination;
        self
    }
}
/// Closed property-only family authoring plan; no callback can move source/input.
/// Definitions and edges publish together or leave the original bank untouched.
/// Each update/edge target must occur at most once in its corresponding list.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct DocStyleFamilyPlan {
    /// New raw paragraph definitions, referenced by Created(index).
    pub paragraphs: Vec<DocParagraphStyle>,
    /// New raw character definitions, referenced by Created(index).
    pub characters: Vec<DocCharacterStyle>,
    /// Definition replacements that preserve existing scoped identities.
    pub paragraph_updates: Vec<(ParagraphStyleId, DocParagraphStyle)>,
    /// Character replacements in the same atomic publication.
    pub character_updates: Vec<(CharacterStyleId, DocCharacterStyle)>,
    /// Complete paragraph relations; omitted targets retain their old edges.
    pub paragraph_relations: Vec<(DocParagraphStyleRef, DocParagraphFamilyRelations)>,
    /// Complete character relations; links may refer to any created paragraph.
    pub character_relations: Vec<(DocCharacterStyleRef, DocCharacterFamilyRelations)>,
}

impl DocStyleFamilyPlan {
    /// This value with [`Self::paragraphs`] set to `paragraphs`.
    #[must_use]
    pub fn with_paragraphs(mut self, paragraphs: Vec<DocParagraphStyle>) -> Self {
        self.paragraphs = paragraphs;
        self
    }

    /// This value with [`Self::characters`] set to `characters`.
    #[must_use]
    pub fn with_characters(mut self, characters: Vec<DocCharacterStyle>) -> Self {
        self.characters = characters;
        self
    }

    /// This value with [`Self::paragraph_updates`] set to `paragraph_updates`.
    #[must_use]
    pub fn with_paragraph_updates(
        mut self,
        paragraph_updates: Vec<(ParagraphStyleId, DocParagraphStyle)>,
    ) -> Self {
        self.paragraph_updates = paragraph_updates;
        self
    }

    /// This value with [`Self::character_updates`] set to `character_updates`.
    #[must_use]
    pub fn with_character_updates(
        mut self,
        character_updates: Vec<(CharacterStyleId, DocCharacterStyle)>,
    ) -> Self {
        self.character_updates = character_updates;
        self
    }

    /// This value with [`Self::paragraph_relations`] set to `paragraph_relations`.
    #[must_use]
    pub fn with_paragraph_relations(
        mut self,
        paragraph_relations: Vec<(DocParagraphStyleRef, DocParagraphFamilyRelations)>,
    ) -> Self {
        self.paragraph_relations = paragraph_relations;
        self
    }

    /// This value with [`Self::character_relations`] set to `character_relations`.
    #[must_use]
    pub fn with_character_relations(
        mut self,
        character_relations: Vec<(DocCharacterStyleRef, DocCharacterFamilyRelations)>,
    ) -> Self {
        self.character_relations = character_relations;
        self
    }
}
/// Accepted scoped creation identities in the same order as the plan.
/// A rejected plan returns no identities and never changes the original allocator.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocStyleFamilyResult {
    /// New paragraph identities, including their allocation tokens.
    pub paragraphs: Vec<ParagraphStyleId>,
    /// New character identities, never interchangeable with paragraph IDs.
    pub characters: Vec<CharacterStyleId>,
}
impl DocStyleFamilyResult {
    fn paragraph(&self, target: &DocParagraphStyleRef) -> Result<ParagraphStyleId, DocStyleError> {
        match target {
            DocParagraphStyleRef::Existing(id) => Ok(id.clone()),
            DocParagraphStyleRef::Created(i) => self
                .paragraphs
                .get(*i)
                .cloned()
                .ok_or(DocStyleError::UnknownStyle),
        }
    }
    fn character(&self, target: &DocCharacterStyleRef) -> Result<CharacterStyleId, DocStyleError> {
        match target {
            DocCharacterStyleRef::Existing(id) => Ok(id.clone()),
            DocCharacterStyleRef::Created(i) => self
                .characters
                .get(*i)
                .cloned()
                .ok_or(DocStyleError::UnknownStyle),
        }
    }
}
impl RichDocModel {
    /// Author a complete family using the existing bank allocator and graph.
    /// Validation uses a detached native draft. Parent edges are checked against
    /// the final graph, so simultaneous reparenting is independent of order.
    /// Empty/same-source plans are silent; the editor wrapper owns one Undo step.
    pub fn author_style_family(
        &mut self,
        plan: &DocStyleFamilyPlan,
    ) -> Result<DocStyleFamilyResult, DocStyleError> {
        let mut draft = self.clone();
        let mut result = DocStyleFamilyResult::default();
        for value in &plan.paragraphs {
            result
                .paragraphs
                .push(draft.create_paragraph_style(value.clone())?);
        }
        for value in &plan.characters {
            result
                .characters
                .push(draft.create_character_style(value.clone())?);
        }
        let mut seen = std::collections::HashSet::new();
        for (id, value) in &plan.paragraph_updates {
            if !seen.insert(id.clone()) {
                return Err(DocStyleError::InvalidDefinition);
            }
            draft.update_paragraph_style(id, value.clone())?;
        }
        let mut seen = std::collections::HashSet::new();
        for (id, value) in &plan.character_updates {
            if !seen.insert(id.clone()) {
                return Err(DocStyleError::InvalidDefinition);
            }
            draft.update_character_style(id, value.clone())?;
        }
        let mut seen = std::collections::HashSet::new();
        for (target, value) in &plan.paragraph_relations {
            let id = result.paragraph(target)?;
            draft
                .paragraph_style(&id)
                .ok_or(DocStyleError::UnknownStyle)?;
            if !seen.insert(id.clone()) {
                return Err(DocStyleError::InvalidDefinition);
            }
            let value = DocParagraphStyleRelations {
                parent: value
                    .parent
                    .as_ref()
                    .map(|v| result.paragraph(v))
                    .transpose()?,
                linked: value
                    .linked
                    .as_ref()
                    .map(|v| result.character(v))
                    .transpose()?,
                successor: value
                    .successor
                    .as_ref()
                    .map(|v| result.paragraph(v))
                    .transpose()?,
                paragraph_fields: value.paragraph_fields,
                own_tabs: value.own_tabs,
                combination: value.combination,
            };
            if value == DocParagraphStyleRelations::default() {
                draft.styles.paragraph_relations.remove(&id.0.key);
            } else {
                draft.styles.paragraph_relations.insert(id.0.key, value);
            }
        }
        let mut seen = std::collections::HashSet::new();
        for (target, value) in &plan.character_relations {
            let id = result.character(target)?;
            draft
                .character_style(&id)
                .ok_or(DocStyleError::UnknownStyle)?;
            if !seen.insert(id.clone()) {
                return Err(DocStyleError::InvalidDefinition);
            }
            let value = DocCharacterStyleRelations {
                parent: value
                    .parent
                    .as_ref()
                    .map(|v| result.character(v))
                    .transpose()?,
                linked: value
                    .linked
                    .as_ref()
                    .map(|v| result.paragraph(v))
                    .transpose()?,
                combination: value.combination,
            };
            if value == DocCharacterStyleRelations::default() {
                draft.styles.character_relations.remove(&id.0.key);
            } else {
                draft.styles.character_relations.insert(id.0.key, value);
            }
        }
        for (id, _) in draft.styles.paragraphs.values() {
            draft.validate_paragraph_relations(id, &draft.paragraph_style_relations(id)?)?;
        }
        for (id, _) in draft.styles.characters.values() {
            draft.validate_character_relations(id, &draft.character_style_relations(id)?)?;
        }
        if !self.styles.memo_eq(&draft.styles) {
            draft.version += 1;
            draft.refresh_all_style_references();
            *self = draft;
        }
        Ok(result)
    }
}
