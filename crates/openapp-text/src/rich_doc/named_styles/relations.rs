//! Raw style graphs captured with immutable bindings; no second live style owner.
use super::*;
use crate::ParagraphStyleFields;
/// Policy for combining a resolved named character layer with its inherited context.
/// Absolute preserves the existing overlay contract. WordToggle opts into boolean
/// toggles between paragraph and character named layers; direct run formatting stays absolute.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DocStyleCombination {
    /// Existing native absolute overlay, including explicit neutral values.
    #[default]
    Absolute,
    /// Word style booleans toggle when true; false leaves the inherited value.
    /// Applies to bold, italic and strike between resolved paragraph/character
    /// layers. basedOn first resolves one named layer; underline and script stay absolute.
    /// Direct run formatting above the named layers always stays absolute.
    WordToggle,
}
/// Stored relationships and explicit neutral intent for one raw paragraph definition.
/// Parent supplies basedOn inheritance, linked retains an association, and successor
/// chooses the style after end-of-paragraph Enter. The native setter validates scoped
/// identities and parent cycles; bindings capture the resulting immutable graph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocParagraphStyleRelations {
    /// Same-kind basedOn parent; cycles and foreign identities refuse.
    pub parent: Option<ParagraphStyleId>,
    /// Linked native character style, retained as an association, not auto-applied.
    pub linked: Option<CharacterStyleId>,
    /// Paragraph style for a new empty paragraph after Enter at the source end.
    /// None keeps the source style. Successor cycles, including self, are valid.
    pub successor: Option<ParagraphStyleId>,
    /// Authored neutral paragraph defaults; nonneutral defaults also override.
    pub paragraph_fields: ParagraphStyleFields,
    /// Whether the raw definition owns its complete tab ruler instead of inheriting.
    pub own_tabs: bool,
    /// Combine the resolved paragraph named layer with inherited character context.
    /// basedOn resolves one layer first; repeated declarations do not add toggles.
    pub combination: DocStyleCombination,
}

impl DocParagraphStyleRelations {
    /// This value with [`Self::parent`] set to `parent`.
    #[must_use]
    pub fn with_parent(mut self, parent: Option<ParagraphStyleId>) -> Self {
        self.parent = parent;
        self
    }

    /// This value with [`Self::linked`] set to `linked`.
    #[must_use]
    pub fn with_linked(mut self, linked: Option<CharacterStyleId>) -> Self {
        self.linked = linked;
        self
    }

    /// This value with [`Self::successor`] set to `successor`.
    #[must_use]
    pub fn with_successor(mut self, successor: Option<ParagraphStyleId>) -> Self {
        self.successor = successor;
        self
    }

    /// This value with [`Self::paragraph_fields`] set to `paragraph_fields`.
    #[must_use]
    pub fn with_paragraph_fields(mut self, paragraph_fields: ParagraphStyleFields) -> Self {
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
/// Stored relationships and named-layer combination for one raw character definition.
/// Parent supplies same-kind basedOn inheritance; linked records a paragraph association
/// without applying it to text. The native setter validates identities and parent cycles,
/// while captured bindings retain their authored graph independently of later bank edits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocCharacterStyleRelations {
    /// Same-kind basedOn parent; cycles and foreign identities refuse.
    pub parent: Option<CharacterStyleId>,
    /// Linked native paragraph style, retained without applying it to text.
    pub linked: Option<ParagraphStyleId>,
    /// Combine the resolved character named layer with paragraph character context.
    /// basedOn resolves one layer first; direct run formatting remains absolute.
    pub combination: DocStyleCombination,
}

impl DocCharacterStyleRelations {
    /// This value with [`Self::parent`] set to `parent`.
    #[must_use]
    pub fn with_parent(mut self, parent: Option<CharacterStyleId>) -> Self {
        self.parent = parent;
        self
    }

    /// This value with [`Self::linked`] set to `linked`.
    #[must_use]
    pub fn with_linked(mut self, linked: Option<ParagraphStyleId>) -> Self {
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
impl PartialEq for StyleStore {
    fn eq(&self, other: &Self) -> bool {
        self.paragraph_defaults == other.paragraph_defaults
            && self.paragraphs == other.paragraphs
            && self.characters == other.characters
            && self.tables == other.tables
            && self.paragraph_relations == other.paragraph_relations
            && self.character_relations == other.character_relations
    }
}
pub(in crate::rich_doc) fn combine(
    raw: &RichStyle,
    base: &RichStyle,
    policy: DocStyleCombination,
) -> RichStyle {
    let mut value = raw.overlay_on(base.clone());
    if policy == DocStyleCombination::WordToggle {
        for (flag, inherited, toggle) in [
            (&mut value.bold, base.bold, raw.bold),
            (&mut value.italic, base.italic, raw.italic),
            (
                &mut value.strikethrough,
                base.strikethrough,
                raw.strikethrough,
            ),
        ] {
            *flag = inherited ^ toggle;
        }
    }
    value
}
impl CharacterStyleBinding {
    /// Raw definition captured before native basedOn resolution.
    pub fn authored_definition(&self) -> &DocCharacterStyle {
        self.graph
            .as_ref()
            .and_then(|g| g.characters.get(&self.id.0.key))
            .map_or(&self.definition, |(_, d)| d)
    }
    /// Captured raw relation instructions, independent of the live model lifetime.
    pub fn relations(&self) -> DocCharacterStyleRelations {
        self.graph
            .as_ref()
            .and_then(|g| g.character_relations.get(&self.id.0.key))
            .cloned()
            .unwrap_or_default()
    }
    pub(crate) fn combine_over(&self, base: &RichStyle) -> RichStyle {
        // Resolve basedOn to one named layer before combining with the
        // paragraph layer; repeated declarations in a same-kind chain are not
        // extra paragraph/character hierarchy boundaries.
        self.graph.as_ref().map_or_else(
            || self.definition.character.overlay_on(base.clone()),
            |g| g.character_over(&self.id, base),
        )
    }
}
impl ParagraphStyleBinding {
    /// Raw definition before parent resolution; neutral intent remains in relations.
    pub fn authored_definition(&self) -> &DocParagraphStyle {
        self.graph
            .as_ref()
            .and_then(|g| g.paragraphs.get(&self.id.0.key))
            .map_or(&self.definition, |(_, d)| d)
    }
    /// Captured raw relationships, including the native Enter successor.
    pub fn relations(&self) -> DocParagraphStyleRelations {
        self.graph
            .as_ref()
            .and_then(|g| g.paragraph_relations.get(&self.id.0.key))
            .cloned()
            .unwrap_or_default()
    }
    pub(in crate::rich_doc) fn successor(&self) -> Option<ParagraphStyleBinding> {
        let graph = self.graph.as_ref()?;
        let target = graph
            .paragraph_relations
            .get(&self.id.0.key)?
            .successor
            .as_ref()?;
        Some(graph.paragraph_binding(target))
    }
}
impl StyleStore {
    fn paragraph_relation(&self, id: &ParagraphStyleId) -> DocParagraphStyleRelations {
        self.paragraph_relations
            .get(&id.0.key)
            .cloned()
            .unwrap_or_default()
    }
    fn character_relation(&self, id: &CharacterStyleId) -> DocCharacterStyleRelations {
        self.character_relations
            .get(&id.0.key)
            .cloned()
            .unwrap_or_default()
    }
    pub(super) fn has_paragraph_edges(&self, id: &ParagraphStyleId) -> bool {
        self.paragraph_relations
            .values()
            .any(|r| r.parent.as_ref() == Some(id) || r.successor.as_ref() == Some(id))
            || self
                .character_relations
                .values()
                .any(|r| r.linked.as_ref() == Some(id))
    }
    pub(super) fn has_character_edges(&self, id: &CharacterStyleId) -> bool {
        self.character_relations
            .values()
            .any(|r| r.parent.as_ref() == Some(id))
            || self
                .paragraph_relations
                .values()
                .any(|r| r.linked.as_ref() == Some(id))
    }
    fn character_over(&self, id: &CharacterStyleId, base: &RichStyle) -> RichStyle {
        let mut chain = Vec::new();
        let mut at = Some(id.clone());
        while let Some(id) = at {
            at = self.character_relation(&id).parent;
            chain.push(id);
        }
        let resolved = chain
            .into_iter()
            .rev()
            .fold(RichStyle::plain(), |inherited, id| {
                self.characters[&id.0.key].1.character.overlay_on(inherited)
            });
        combine(&resolved, base, self.character_relation(id).combination)
    }
    fn resolved_paragraph(&self, id: &ParagraphStyleId) -> DocParagraphStyle {
        let resolved = self
            .paragraph_defaults
            .as_ref()
            .map(|binding| binding.resolved_paragraph());
        self.resolved_paragraph_over(id, resolved.as_ref())
    }
    pub(super) fn resolved_paragraph_over(
        &self,
        id: &ParagraphStyleId,
        defaults: Option<&DocParagraphDefaults>,
    ) -> DocParagraphStyle {
        let mut chain = Vec::new();
        let mut at = Some(id.clone());
        while let Some(id) = at {
            at = self.paragraph_relation(&id).parent;
            chain.push(id);
        }
        let root = chain.pop().expect("live style chain");
        let mut value = self.paragraphs[&root.0.key].1.as_ref().clone();
        let ordinary = crate::ParagraphTabs::ordinary();
        if let Some(defaults) = defaults {
            let relation = self.paragraph_relation(&root);
            let format = ParagraphFormatting {
                direct: relation.paragraph_fields,
                ..ParagraphFormatting::default()
            };
            value.paragraph = format.overlay(value.paragraph, defaults.paragraph);
            let baseline = defaults.tab_stops.resolved_over(&ordinary);
            value.tab_stops = if relation.own_tabs || value.tab_stops != ordinary {
                value.tab_stops.resolved_over(&baseline)
            } else {
                baseline
            };
        } else {
            value.tab_stops = value.tab_stops.resolved_over(&ordinary);
        }
        for id in chain.into_iter().rev() {
            let raw = &self.paragraphs[&id.0.key].1;
            let relation = self.paragraph_relation(&id);
            let format = ParagraphFormatting {
                direct: relation.paragraph_fields,
                ..ParagraphFormatting::default()
            };
            value = DocParagraphStyle {
                name: raw.name.clone(),
                paragraph: format.overlay(raw.paragraph, value.paragraph),
                tab_stops: if relation.own_tabs || raw.tab_stops != ordinary {
                    raw.tab_stops.resolved_over(&value.tab_stops)
                } else {
                    value.tab_stops
                },
                character: raw.character.overlay_on(value.character),
            };
        }
        value
    }
    fn capture_graph(
        &self,
        paragraph: Option<&ParagraphStyleId>,
        character: Option<&CharacterStyleId>,
    ) -> Option<Arc<Self>> {
        let mut ps = std::collections::BTreeSet::new();
        let mut cs = std::collections::BTreeSet::new();
        let mut pending_p = paragraph.cloned().into_iter().collect::<Vec<_>>();
        let mut pending_c = character.cloned().into_iter().collect::<Vec<_>>();
        while !pending_p.is_empty() || !pending_c.is_empty() {
            while let Some(id) = pending_p.pop() {
                if !ps.insert(id.0.key) {
                    continue;
                }
                let rel = self.paragraph_relation(&id);
                pending_p.extend(rel.parent);
                pending_p.extend(rel.successor);
                pending_c.extend(rel.linked);
            }
            while let Some(id) = pending_c.pop() {
                if !cs.insert(id.0.key) {
                    continue;
                }
                let rel = self.character_relation(&id);
                pending_c.extend(rel.parent);
                pending_p.extend(rel.linked);
            }
        }
        if self.paragraph_defaults.is_none()
            && !ps.iter().any(|k| self.paragraph_relations.contains_key(k))
            && !cs.iter().any(|k| self.character_relations.contains_key(k))
            && !ps
                .iter()
                .any(|k| self.paragraphs[k].1.tab_stops.overlay_edits().is_some())
        {
            return None;
        }
        let mut graph = self.clone();
        graph.paragraph_origins.clear();
        graph.character_origins.clear();
        graph.table_origins.clear();
        graph.paragraphs.retain(|key, _| ps.contains(key));
        graph.characters.retain(|key, _| cs.contains(key));
        graph.paragraph_relations.retain(|key, _| ps.contains(key));
        graph.character_relations.retain(|key, _| cs.contains(key));
        Some(Arc::new(graph))
    }
    pub(super) fn paragraph_binding(&self, id: &ParagraphStyleId) -> ParagraphStyleBinding {
        ParagraphStyleBinding {
            id: id.clone(),
            definition: Arc::new(self.resolved_paragraph(id)),
            graph: self.capture_graph(Some(id), None),
        }
    }
    pub(super) fn character_binding(&self, id: &CharacterStyleId) -> CharacterStyleBinding {
        let definition = if self.character_relation(id).parent.is_none() {
            self.characters[&id.0.key].1.clone()
        } else {
            Arc::new(DocCharacterStyle {
                name: self.characters[&id.0.key].1.name.clone(),
                character: self.character_over(id, &RichStyle::plain()),
            })
        };
        CharacterStyleBinding {
            id: id.clone(),
            definition,
            graph: self.capture_graph(None, Some(id)),
        }
    }
    fn paragraph_origin(&self, source: &ParagraphStyleId, target: &ParagraphStyleId) -> bool {
        source == target
            || self
                .paragraph_origins
                .iter()
                .any(|(old, native)| old == source && native == target)
    }
    fn character_origin(&self, source: &CharacterStyleId, target: &CharacterStyleId) -> bool {
        source == target
            || self
                .character_origins
                .iter()
                .any(|(old, native)| old == source && native == target)
    }
    pub(super) fn note_paragraph_origin(
        &mut self,
        source: &ParagraphStyleId,
        target: &ParagraphStyleId,
    ) {
        if source != target && !self.paragraph_origin(source, target) {
            self.paragraph_origins
                .push((source.clone(), target.clone()));
        }
    }
    pub(super) fn note_character_origin(
        &mut self,
        source: &CharacterStyleId,
        target: &CharacterStyleId,
    ) {
        if source != target && !self.character_origin(source, target) {
            self.character_origins
                .push((source.clone(), target.clone()));
        }
    }
    pub(super) fn adopt_graph(&mut self, source: &Self, root: StyleGraphRoot<'_>) -> GraphMapping {
        let exact = source.paragraphs.iter().all(|(key, node)| {
            self.paragraphs.get(key) == Some(node)
                && self.paragraph_relations.get(key) == source.paragraph_relations.get(key)
        }) && source.characters.iter().all(|(key, node)| {
            self.characters.get(key) == Some(node)
                && self.character_relations.get(key) == source.character_relations.get(key)
        });
        let mut maps: GraphMapping = (BTreeMap::new(), BTreeMap::new());
        if exact {
            maps.0.extend(
                source
                    .paragraphs
                    .iter()
                    .map(|(&key, (id, _))| (key, id.clone())),
            );
            maps.1.extend(
                source
                    .characters
                    .iter()
                    .map(|(&key, (id, _))| (key, id.clone())),
            );
            return maps;
        }
        // Reuse matching original-source closures, including a shared parent
        // reached through separately captured child graphs. Equal values or
        // labels alone never authorize merging distinct native graph nodes.
        let roots = std::iter::once(root)
            .chain(
                source
                    .paragraphs
                    .values()
                    .map(|(id, _)| StyleGraphRoot::Paragraph(id)),
            )
            .chain(
                source
                    .characters
                    .values()
                    .map(|(id, _)| StyleGraphRoot::Character(id)),
            );
        for root in roots {
            let mapped = match root {
                StyleGraphRoot::Paragraph(id) => maps.0.contains_key(&id.0.key),
                StyleGraphRoot::Character(id) => maps.1.contains_key(&id.0.key),
            };
            if !mapped {
                if let Some(reused) = equivalent_graph(self, source, root, &maps) {
                    maps = reused;
                }
            }
        }
        let new_p = source
            .paragraphs
            .keys()
            .filter(|key| !maps.0.contains_key(key))
            .copied()
            .collect::<Vec<_>>();
        let new_c = source
            .characters
            .keys()
            .filter(|key| !maps.1.contains_key(key))
            .copied()
            .collect::<Vec<_>>();
        for &key in &new_p {
            maps.0.insert(key, ParagraphStyleId(self.mint()));
        }
        for &key in &new_c {
            maps.1.insert(key, CharacterStyleId(self.mint()));
        }
        for key in new_p {
            let id = maps.0[&key].clone();
            self.paragraphs
                .insert(id.0.key, (id.clone(), source.paragraphs[&key].1.clone()));
            if let Some(rel) = source.paragraph_relations.get(&key) {
                let mut rel = rel.clone();
                rel.parent = rel.parent.map(|id| maps.0[&id.0.key].clone());
                rel.successor = rel.successor.map(|id| maps.0[&id.0.key].clone());
                rel.linked = rel.linked.map(|id| maps.1[&id.0.key].clone());
                self.paragraph_relations.insert(id.0.key, rel);
            }
        }
        for key in new_c {
            let id = maps.1[&key].clone();
            self.characters
                .insert(id.0.key, (id.clone(), source.characters[&key].1.clone()));
            if let Some(rel) = source.character_relations.get(&key) {
                let mut rel = rel.clone();
                rel.parent = rel.parent.map(|id| maps.1[&id.0.key].clone());
                rel.linked = rel.linked.map(|id| maps.0[&id.0.key].clone());
                self.character_relations.insert(id.0.key, rel);
            }
        }
        for (&key, (id, _)) in &source.paragraphs {
            self.note_paragraph_origin(id, &maps.0[&key]);
        }
        for (&key, (id, _)) in &source.characters {
            self.note_character_origin(id, &maps.1[&key]);
        }
        maps
    }
}
impl RichDocModel {
    /// Read raw native paragraph relationships, including identity-preserving links.
    pub fn paragraph_style_relations(
        &self,
        id: &ParagraphStyleId,
    ) -> Result<DocParagraphStyleRelations, DocStyleError> {
        self.paragraph_style(id)
            .ok_or(DocStyleError::UnknownStyle)?;
        Ok(self.styles.paragraph_relation(id))
    }
    /// Read raw native character relationships.
    pub fn character_style_relations(
        &self,
        id: &CharacterStyleId,
    ) -> Result<DocCharacterStyleRelations, DocStyleError> {
        self.character_style(id)
            .ok_or(DocStyleError::UnknownStyle)?;
        Ok(self.styles.character_relation(id))
    }
    /// Replace paragraph relationships atomically. Parent cycles refuse; successor
    /// and link cycles are valid, finite stored edges and block referenced deletion.
    pub fn set_paragraph_style_relations(
        &mut self,
        id: &ParagraphStyleId,
        value: DocParagraphStyleRelations,
    ) -> Result<bool, DocStyleError> {
        self.validate_paragraph_relations(id, &value)?;
        if self.styles.paragraph_relation(id) == value {
            return Ok(false);
        }
        if value == DocParagraphStyleRelations::default() {
            self.styles.paragraph_relations.remove(&id.0.key);
        } else {
            self.styles.paragraph_relations.insert(id.0.key, value);
        }
        self.version += 1;
        self.refresh_all_style_references();
        Ok(true)
    }
    /// Replace character relationships with the same scoped/cycle/history policy.
    pub fn set_character_style_relations(
        &mut self,
        id: &CharacterStyleId,
        value: DocCharacterStyleRelations,
    ) -> Result<bool, DocStyleError> {
        self.validate_character_relations(id, &value)?;
        if self.styles.character_relation(id) == value {
            return Ok(false);
        }
        if value == DocCharacterStyleRelations::default() {
            self.styles.character_relations.remove(&id.0.key);
        } else {
            self.styles.character_relations.insert(id.0.key, value);
        }
        self.version += 1;
        self.refresh_all_style_references();
        Ok(true)
    }
    pub(super) fn refresh_all_style_references(&mut self) {
        let ps = self
            .styles
            .paragraphs
            .values()
            .map(|(id, _)| self.styles.paragraph_binding(id))
            .collect::<Vec<_>>();
        let cs = self
            .styles
            .characters
            .values()
            .map(|(id, _)| self.styles.character_binding(id))
            .collect::<Vec<_>>();
        for binding in ps {
            self.refresh_paragraph_references(&binding.id, &binding);
        }
        for binding in cs {
            self.refresh_character_references(&binding.id, Some(&binding));
        }
    }
}

impl openapp_geo::MemoEq for StyleStore {
    fn memo_eq(&self, other: &Self) -> bool {
        // A binding's graph contains authored nodes/edges. Allocator high-water
        // and the store scope pointer have no additional formatting meaning;
        // every node's scoped identity is compared in the maps themselves.
        self.paragraph_defaults.memo_eq(&other.paragraph_defaults)
            && self.paragraphs.memo_eq(&other.paragraphs)
            && self.characters.memo_eq(&other.characters)
            && self.tables.memo_eq(&other.tables)
            && self.paragraph_relations.memo_eq(&other.paragraph_relations)
            && self.character_relations.memo_eq(&other.character_relations)
    }
}
openapp_geo::reflexive_eq!(DocParagraphStyleRelations);
openapp_geo::reflexive_eq!(DocCharacterStyleRelations);

fn equivalent_graph(
    target: &StyleStore,
    source: &StyleStore,
    root: StyleGraphRoot<'_>,
    fixed: &GraphMapping,
) -> Option<GraphMapping> {
    fn edge<T: Clone + Eq>(
        key: Option<u64>,
        id: Option<&T>,
        map: &mut BTreeMap<u64, T>,
        pending: &mut Vec<u64>,
    ) -> bool {
        match (key, id) {
            (None, None) => true,
            (Some(key), Some(id)) => {
                if let Some(old) = map.get(&key) {
                    return old == id;
                }
                if map.values().any(|old| old == id) {
                    return false;
                }
                map.insert(key, id.clone());
                pending.push(key);
                true
            }
            _ => false,
        }
    }
    fn walk(
        t: &StyleStore,
        s: &StyleStore,
        root: StyleGraphRoot<'_>,
        mut ps: BTreeMap<u64, ParagraphStyleId>,
        mut cs: BTreeMap<u64, CharacterStyleId>,
    ) -> Option<GraphMapping> {
        let (mut pending_p, mut pending_c) = match root {
            StyleGraphRoot::Paragraph(id) => (vec![id.0.key], vec![]),
            StyleGraphRoot::Character(id) => (vec![], vec![id.0.key]),
        };
        while !pending_p.is_empty() || !pending_c.is_empty() {
            while let Some(key) = pending_p.pop() {
                let id = ps.get(&key)?.clone();
                if !t.paragraph_origin(&s.paragraphs.get(&key)?.0, &id)
                    || s.paragraphs.get(&key)?.1 != t.paragraphs.get(&id.0.key)?.1
                {
                    return None;
                }
                let a = s.paragraph_relation(&s.paragraphs[&key].0);
                let b = t.paragraph_relation(&id);
                if a.paragraph_fields != b.paragraph_fields
                    || a.own_tabs != b.own_tabs
                    || a.combination != b.combination
                    || !edge(
                        a.parent.as_ref().map(|id| id.0.key),
                        b.parent.as_ref(),
                        &mut ps,
                        &mut pending_p,
                    )
                    || !edge(
                        a.successor.as_ref().map(|id| id.0.key),
                        b.successor.as_ref(),
                        &mut ps,
                        &mut pending_p,
                    )
                    || !edge(
                        a.linked.as_ref().map(|id| id.0.key),
                        b.linked.as_ref(),
                        &mut cs,
                        &mut pending_c,
                    )
                {
                    return None;
                }
            }
            while let Some(key) = pending_c.pop() {
                let id = cs.get(&key)?.clone();
                if !t.character_origin(&s.characters.get(&key)?.0, &id)
                    || s.characters.get(&key)?.1 != t.characters.get(&id.0.key)?.1
                {
                    return None;
                }
                let a = s.character_relation(&s.characters[&key].0);
                let b = t.character_relation(&id);
                if a.combination != b.combination
                    || !edge(
                        a.parent.as_ref().map(|id| id.0.key),
                        b.parent.as_ref(),
                        &mut cs,
                        &mut pending_c,
                    )
                    || !edge(
                        a.linked.as_ref().map(|id| id.0.key),
                        b.linked.as_ref(),
                        &mut ps,
                        &mut pending_p,
                    )
                {
                    return None;
                }
            }
        }
        Some((ps, cs))
    }
    // Source identity restricts candidates; edges force a finite bijection.
    // Previously chosen shared nodes stay fixed across this import packet.
    match root {
        StyleGraphRoot::Paragraph(id) => target
            .paragraphs
            .values()
            .filter(|(native, raw)| {
                target.paragraph_origin(id, native) && raw == &source.paragraphs[&id.0.key].1
            })
            .find_map(|(candidate, _)| {
                if fixed.0.values().any(|old| old == candidate) {
                    return None;
                }
                let (mut ps, cs) = fixed.clone();
                ps.insert(id.0.key, candidate.clone());
                walk(target, source, root, ps, cs)
            }),
        StyleGraphRoot::Character(id) => target
            .characters
            .values()
            .filter(|(native, raw)| {
                target.character_origin(id, native) && raw == &source.characters[&id.0.key].1
            })
            .find_map(|(candidate, _)| {
                if fixed.1.values().any(|old| old == candidate) {
                    return None;
                }
                let (ps, mut cs) = fixed.clone();
                cs.insert(id.0.key, candidate.clone());
                walk(target, source, root, ps, cs)
            }),
    }
}

impl RichDocModel {
    pub(super) fn validate_paragraph_relations(
        &self,
        id: &ParagraphStyleId,
        value: &DocParagraphStyleRelations,
    ) -> Result<(), DocStyleError> {
        self.paragraph_style(id)
            .ok_or(DocStyleError::UnknownStyle)?;
        if let Some(target) = &value.linked {
            self.character_style(target)
                .ok_or(DocStyleError::UnknownStyle)?;
        }
        if let Some(target) = &value.successor {
            self.paragraph_style(target)
                .ok_or(DocStyleError::UnknownStyle)?;
        }
        let mut seen = std::collections::HashSet::new();
        let mut parent = value.parent.as_ref();
        while let Some(at) = parent {
            self.paragraph_style(at)
                .ok_or(DocStyleError::UnknownStyle)?;
            if at == id || !seen.insert(at.clone()) {
                return Err(DocStyleError::Cycle);
            }
            parent = self
                .styles
                .paragraph_relations
                .get(&at.0.key)
                .and_then(|r| r.parent.as_ref());
        }
        Ok(())
    }
    pub(super) fn validate_character_relations(
        &self,
        id: &CharacterStyleId,
        value: &DocCharacterStyleRelations,
    ) -> Result<(), DocStyleError> {
        self.character_style(id)
            .ok_or(DocStyleError::UnknownStyle)?;
        if let Some(target) = &value.linked {
            self.paragraph_style(target)
                .ok_or(DocStyleError::UnknownStyle)?;
        }
        let mut seen = std::collections::HashSet::new();
        let mut parent = value.parent.as_ref();
        while let Some(at) = parent {
            self.character_style(at)
                .ok_or(DocStyleError::UnknownStyle)?;
            if at == id || !seen.insert(at.clone()) {
                return Err(DocStyleError::Cycle);
            }
            parent = self
                .styles
                .character_relations
                .get(&at.0.key)
                .and_then(|r| r.parent.as_ref());
        }
        Ok(())
    }
}

impl ParagraphStyleBinding {
    pub(in crate::rich_doc) fn character_over(&self, base: &RichStyle) -> RichStyle {
        combine(
            &self.definition.character,
            base,
            self.relations().combination,
        )
    }
    pub(in crate::rich_doc) fn paragraph_over(
        &self,
        defaults: Option<&DocParagraphDefaults>,
    ) -> DocParagraphStyle {
        if let Some(graph) = &self.graph {
            return graph.resolved_paragraph_over(&self.id, defaults);
        }
        let mut value = self.definition.as_ref().clone();
        if let Some(defaults) = defaults {
            value.paragraph =
                ParagraphFormatting::default().overlay(value.paragraph, defaults.paragraph);
            value.tab_stops = if value.tab_stops == crate::ParagraphTabs::ordinary() {
                defaults.tab_stops.clone()
            } else {
                value.tab_stops.resolved_over(&defaults.tab_stops)
            };
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DocEditState, DocHistory, SnapshotSource};
    fn p(name: &str) -> DocParagraphStyle {
        DocParagraphStyle {
            name: name.into(),
            paragraph: Default::default(),
            character: RichStyle::plain(),
            tab_stops: crate::ParagraphTabs::ordinary(),
        }
    }
    fn c(name: &str, bold: bool) -> DocCharacterStyle {
        DocCharacterStyle {
            name: name.into(),
            character: RichStyle {
                bold,
                ..RichStyle::plain()
            },
        }
    }
    fn point(m: &RichDocModel, index: usize, pos: usize) -> DocSelection {
        DocSelection {
            caret: DocAddress::Document {
                block: m.block(index).id(),
                pos: BytePos(pos),
                affinity: Affinity::Downstream,
            },
            anchor: None,
        }
    }
    #[test]
    fn parent_edits_propagate_to_existing_body_cell_and_region_bindings() {
        let mut m = RichDocModel::new();
        let mut parent = p("same");
        parent.paragraph.font_size = Some(20.0);
        parent.paragraph.align = crate::TextAlign::Center;
        parent.character.bold = true;
        let base = m.create_paragraph_style(parent.clone()).unwrap();
        let child = m.create_paragraph_style(p("same")).unwrap();
        let mut fields = ParagraphStyleFields::EMPTY;
        fields.insert(ParagraphStyleField::Alignment);
        m.set_paragraph_style_relations(
            &child,
            DocParagraphStyleRelations {
                parent: Some(base.clone()),
                paragraph_fields: fields,
                ..Default::default()
            },
        )
        .unwrap();
        let binding = m.paragraph_style_binding(&child).unwrap();
        assert_eq!(binding.definition().paragraph.font_size, Some(20.0));
        assert_eq!(
            binding.definition().paragraph.align,
            crate::TextAlign::Start
        );
        let formatting = ParagraphFormatting {
            named_style: Some(binding),
            ..Default::default()
        };
        m.push_stored_paragraph(
            StyledString::with_text("body", RichStyle::plain()),
            Default::default(),
            formatting.clone(),
        )
        .unwrap();
        m.push_table(1, 1);
        let mut cell = StyledParagraphCell::with_text("cell", RichStyle::plain());
        cell.paras[0].formatting = formatting.clone();
        assert!(m.set_table_cell(1, CellAddr::new(0, 0), cell));
        let region = m
            .create_region(vec![RegionParagraphContent {
                text: StyledString::with_text("region", RichStyle::plain()),
                formatting,
                ..Default::default()
            }])
            .unwrap();
        parent.paragraph.font_size = Some(26.0);
        m.update_paragraph_style(&base, parent).unwrap();
        assert_eq!(m.paragraph(0).effective_props().font_size, Some(26.0));
        assert_eq!(
            m.block(1).as_table().unwrap().cell_or_default(0, 0).paras[0]
                .effective_props()
                .font_size,
            Some(26.0)
        );
        assert_eq!(
            m.region(region).unwrap().paragraphs()[0]
                .effective_props()
                .font_size,
            Some(26.0)
        );
        assert!(
            m.paragraph(0)
                .formatting()
                .effective_run(m.paragraph(0).props(), &RichStyle::plain())
                .bold
        );
    }
    #[test]
    fn word_layer_toggles_leave_based_on_and_direct_formatting_explicit() {
        let mut m = RichDocModel::new();
        let parent = m.create_character_style(c("base", true)).unwrap();
        let child = m.create_character_style(c("derived", true)).unwrap();
        m.set_character_style_relations(
            &child,
            DocCharacterStyleRelations {
                parent: Some(parent),
                combination: DocStyleCombination::WordToggle,
                ..Default::default()
            },
        )
        .unwrap();
        let binding = m.character_style_binding(&child).unwrap();
        assert!(
            binding.definition().character.bold,
            "basedOn resolves a single named layer"
        );
        let paragraph = RichStyle {
            bold: true,
            ..RichStyle::plain()
        };
        let run = RichStyle {
            named_style: Some(binding),
            ..RichStyle::plain()
        };
        assert!(
            !run.effective_over(&paragraph).bold,
            "paragraph plus character bold toggles off"
        );
        let mut direct = run.clone();
        direct.direct.insert(crate::RunStyleField::Bold);
        direct.bold = true;
        assert!(direct.effective_over(&paragraph).bold);
        let absolute = m.create_character_style(c("absolute", true)).unwrap();
        let run = RichStyle {
            named_style: Some(m.character_style_binding(&absolute).unwrap()),
            ..RichStyle::plain()
        };
        assert!(
            run.effective_over(&paragraph).bold,
            "legacy native policy remains absolute"
        );
    }
    #[test]
    fn malformed_edges_refuse_atomically_while_link_and_successor_cycles_remain_finite() {
        let mut m = RichDocModel::new();
        let a = m.create_paragraph_style(p("a")).unwrap();
        let b = m.create_paragraph_style(p("b")).unwrap();
        let c = m.create_character_style(c("c", false)).unwrap();
        m.set_paragraph_style_relations(
            &b,
            DocParagraphStyleRelations {
                parent: Some(a.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let v = m.version();
        assert_eq!(
            m.set_paragraph_style_relations(
                &a,
                DocParagraphStyleRelations {
                    parent: Some(b.clone()),
                    ..Default::default()
                }
            ),
            Err(DocStyleError::Cycle)
        );
        assert_eq!(m.version(), v);
        let mut foreign = RichDocModel::new();
        let other = foreign.create_paragraph_style(p("a")).unwrap();
        assert_eq!(
            m.set_paragraph_style_relations(
                &a,
                DocParagraphStyleRelations {
                    parent: Some(other),
                    ..Default::default()
                }
            ),
            Err(DocStyleError::UnknownStyle)
        );
        assert_eq!(m.version(), v);
        assert_eq!(m.remove_paragraph_style(&a), Err(DocStyleError::InUse));
        m.set_paragraph_style_relations(
            &a,
            DocParagraphStyleRelations {
                linked: Some(c.clone()),
                successor: Some(b.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        m.set_character_style_relations(
            &c,
            DocCharacterStyleRelations {
                linked: Some(a.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let binding = m.paragraph_style_binding(&a).unwrap();
        assert_eq!(binding.successor().unwrap().id(), &b);
        assert_eq!(m.remove_character_style(&c), Err(DocStyleError::InUse));
    }
    #[test]
    fn stored_adoption_retains_shared_parent_successor_graph_and_future_updates() {
        let mut source = RichDocModel::new();
        let mut base = p("base");
        base.paragraph.font_size = Some(20.0);
        let base = source.create_paragraph_style(base).unwrap();
        let child = source.create_paragraph_style(p("child")).unwrap();
        source
            .set_paragraph_style_relations(
                &child,
                DocParagraphStyleRelations {
                    parent: Some(base.clone()),
                    successor: Some(base),
                    ..Default::default()
                },
            )
            .unwrap();
        let formatting = ParagraphFormatting {
            named_style: Some(source.paragraph_style_binding(&child).unwrap()),
            ..Default::default()
        };
        drop(source);
        let mut target = RichDocModel::new();
        for text in ["one", "two"] {
            target
                .push_stored_paragraph(
                    StyledString::with_text(text, RichStyle::plain()),
                    Default::default(),
                    formatting.clone(),
                )
                .unwrap();
        }
        assert_eq!(
            target.paragraph_styles().count(),
            2,
            "one imported graph, not one graph per paragraph"
        );
        let first = target
            .paragraph(0)
            .formatting()
            .named_style
            .as_ref()
            .unwrap()
            .id()
            .clone();
        let second = target
            .paragraph(1)
            .formatting()
            .named_style
            .as_ref()
            .unwrap()
            .id()
            .clone();
        assert_eq!(first, second);
        assert_ne!(&first, formatting.named_style.as_ref().unwrap().id());
        let rel = target.paragraph_style_relations(&first).unwrap();
        assert_eq!(rel.parent, rel.successor);
        let parent = rel.parent.unwrap();
        let mut raw = target.paragraph_style(&parent).unwrap().clone();
        raw.paragraph.font_size = Some(32.0);
        target.update_paragraph_style(&parent, raw).unwrap();
        assert_eq!(target.paragraph(1).effective_props().font_size, Some(32.0));
    }
    fn imported_children(same_labels: bool) -> RichDocModel {
        let mut source = RichDocModel::new();
        let mut value = p("parent");
        value.paragraph.font_size = Some(20.0);
        let parent = source.create_paragraph_style(value).unwrap();
        let a = source.create_paragraph_style(p("child a")).unwrap();
        let b = source
            .create_paragraph_style(p(if same_labels { "child a" } else { "child b" }))
            .unwrap();
        for id in [&a, &b] {
            source
                .set_paragraph_style_relations(
                    id,
                    DocParagraphStyleRelations {
                        parent: Some(parent.clone()),
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        let mut target = RichDocModel::new();
        for id in [&a, &b] {
            target
                .push_stored_paragraph(
                    StyledString::with_text("child", RichStyle::plain()),
                    Default::default(),
                    ParagraphFormatting {
                        named_style: Some(source.paragraph_style_binding(id).unwrap()),
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        target
    }
    #[test]
    fn style_adoption_preserves_one_shared_parent_across_distinct_root_graphs() {
        let mut target = imported_children(false);
        let ids = (0..2)
            .map(|i| {
                target
                    .paragraph(i)
                    .formatting()
                    .named_style
                    .as_ref()
                    .unwrap()
                    .id()
                    .clone()
            })
            .collect::<Vec<_>>();
        let a = target
            .paragraph_style_relations(&ids[0])
            .unwrap()
            .parent
            .unwrap();
        let b = target
            .paragraph_style_relations(&ids[1])
            .unwrap()
            .parent
            .unwrap();
        assert_eq!(
            a, b,
            "one original source parent must remain one editable native definition"
        );
        assert_eq!(target.paragraph_styles().count(), 3);
        let mut value = target.paragraph_style(&a).unwrap().clone();
        value.paragraph.font_size = Some(30.0);
        target.update_paragraph_style(&a, value).unwrap();
        assert_eq!(target.paragraph(0).effective_props().font_size, Some(30.0));
        assert_eq!(target.paragraph(1).effective_props().font_size, Some(30.0));
    }
    #[test]
    fn style_adoption_preserves_distinct_equal_label_and_value_source_nodes() {
        let target = imported_children(true);
        let a = target
            .paragraph(0)
            .formatting()
            .named_style
            .as_ref()
            .unwrap()
            .id();
        let b = target
            .paragraph(1)
            .formatting()
            .named_style
            .as_ref()
            .unwrap()
            .id();
        assert_ne!(
            a, b,
            "equal labels and properties cannot merge distinct graph nodes"
        );
        assert_eq!(target.paragraph_styles().count(), 3);
    }
    #[test]
    fn shared_end_split_uses_successor_in_body_cell_region_and_native_undo() {
        let mut m = RichDocModel::new();
        let body = m.create_paragraph_style(p("body")).unwrap();
        let mut heading = p("heading");
        heading.paragraph.heading = Some(HeadingLevel::H1);
        let heading = m.create_paragraph_style(heading).unwrap();
        m.set_paragraph_style_relations(
            &heading,
            DocParagraphStyleRelations {
                successor: Some(body.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let format = ParagraphFormatting {
            named_style: Some(m.paragraph_style_binding(&heading).unwrap()),
            ..Default::default()
        };
        m.push_stored_paragraph(
            StyledString::with_text("title", RichStyle::plain()),
            Default::default(),
            format.clone(),
        )
        .unwrap();
        m.push_table(1, 1);
        let mut cell = StyledParagraphCell::with_text("title", RichStyle::plain());
        cell.paras[0].formatting = format.clone();
        assert!(m.set_table_cell(1, CellAddr::new(0, 0), cell));
        let region = m
            .create_region(vec![RegionParagraphContent {
                text: StyledString::with_text("title", RichStyle::plain()),
                formatting: format,
                ..Default::default()
            }])
            .unwrap();
        let selections = [
            point(&m, 0, 5),
            DocSelection {
                caret: m
                    .address_of(ResolvedDocAddress::Cell {
                        caret: CellCaret {
                            block: 1,
                            row: 0,
                            col: 0,
                            pos: BytePos(5),
                        },
                        affinity: Affinity::Downstream,
                    })
                    .unwrap(),
                anchor: None,
            },
            DocSelection {
                caret: m
                    .address_of(ResolvedDocAddress::Region {
                        region,
                        paragraph: 0,
                        pos: BytePos(5),
                        affinity: Affinity::Downstream,
                    })
                    .unwrap(),
                anchor: None,
            },
        ];
        // Stable addresses survive the earlier body split shifting table ordinals.
        for selection in selections {
            m.edit_text(selection, DocTextEdit::Insert("\n")).unwrap();
        }
        assert_eq!(
            m.paragraph(1)
                .formatting()
                .named_style
                .as_ref()
                .unwrap()
                .id(),
            &body
        );
        let table = m.blocks().find_map(|b| b.as_table()).unwrap();
        assert_eq!(
            table.cell_or_default(0, 0).paras[1]
                .formatting
                .named_style
                .as_ref()
                .unwrap()
                .id(),
            &body
        );
        assert_eq!(
            m.region(region).unwrap().paragraphs()[1]
                .formatting()
                .named_style
                .as_ref()
                .unwrap()
                .id(),
            &body
        );
        let before = m.clone();
        let selection = point(&m, 0, 2);
        let state = DocEditState {
            selection,
            body_return: selection.caret,
            selected_atomic: None,
            region_occurrence: None,
        };
        let mut h = DocHistory::new();
        h.snapshot_state(&m, state, SnapshotSource::Structural);
        m.edit_text(selection, DocTextEdit::Insert("\n")).unwrap();
        assert_eq!(
            m.paragraph(1)
                .formatting()
                .named_style
                .as_ref()
                .unwrap()
                .id(),
            &heading,
            "middle split retains source style"
        );
        assert!(h.undo_state(&mut m, state).is_some());
        assert_eq!(m.full_text(), before.full_text());
    }
}

openapp_geo::reflexive_eq!(DocStyleCombination);
