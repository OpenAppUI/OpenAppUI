//! Transaction-local definition adoption; no model, text, history or clock owner.
use super::*;
use openapp_geo::MemoEq as _;

/// A small unpublished clone of the existing native bank. Commit only beside
/// an accepted carrier write; dropping a refused/no-op plan changes nothing.
pub(in crate::rich_doc) struct StyleAdoption {
    bank: StyleStore,
    lists: super::super::lists::ListStore,
    list_sources: Vec<(ListInstanceId, Arc<DocListDefinition>)>,
    graphs: Vec<(Arc<StyleStore>, GraphMapping)>,
    characters: Vec<(CharacterStyleBinding, CharacterStyleBinding)>,
    paragraphs: Vec<(ParagraphStyleBinding, ParagraphStyleBinding)>,
    tables: Vec<(TableStyleBinding, TableStyleBinding)>,
}
impl StyleAdoption {
    pub(in crate::rich_doc) fn new(
        bank: &StyleStore,
        lists: &super::super::lists::ListStore,
    ) -> Self {
        Self {
            bank: bank.clone(),
            lists: lists.clone(),
            list_sources: Vec::new(),
            graphs: Vec::new(),
            characters: Vec::new(),
            paragraphs: Vec::new(),
            tables: Vec::new(),
        }
    }
    fn graph(&mut self, source: &Arc<StyleStore>, root: StyleGraphRoot<'_>) -> GraphMapping {
        if let Some((_, mapping)) = self.graphs.iter().find(|(old, _)| old == source) {
            return mapping.clone();
        }
        let mut native = source.as_ref().clone();
        for (_, raw) in native.paragraphs.values_mut() {
            self.props(&mut Arc::make_mut(raw).paragraph);
        }
        let (ps, cs) = self.bank.adopt_graph(&native, root);
        self.graphs.push((source.clone(), (ps.clone(), cs.clone())));
        (ps, cs)
    }
    fn character(&mut self, source: &CharacterStyleBinding) -> CharacterStyleBinding {
        if let Some((_, binding)) = self.characters.iter().find(|(old, _)| old.memo_eq(source)) {
            return binding.clone();
        }
        if let Some(graph) = &source.graph {
            let (_, characters) = self.graph(graph, StyleGraphRoot::Character(&source.id));
            let binding = self.bank.character_binding(&characters[&source.id.0.key]);
            self.characters.push((source.clone(), binding.clone()));
            return binding;
        }
        // Full binding equality includes the immutable captured definition.
        // The same scoped ID can name two different historical snapshots.
        if let Some((_, adopted)) = self.characters.iter().find(|(old, _)| old.memo_eq(source)) {
            return adopted.clone();
        }
        let exact_id = self
            .bank
            .characters
            .get(&source.id.0.key)
            .filter(|(id, definition)| {
                id == &source.id
                    && !self.bank.character_relations.contains_key(&id.0.key)
                    && definition.as_ref().memo_eq(source.definition())
            });
        let binding = if let Some((id, definition)) = exact_id {
            CharacterStyleBinding {
                id: id.clone(),
                definition: definition.clone(),
                graph: None,
            }
        } else if let Some((id, definition)) =
            self.bank.characters.values().find(|(id, definition)| {
                !self.bank.character_relations.contains_key(&id.0.key)
                    && definition.as_ref().memo_eq(source.definition())
            })
        {
            CharacterStyleBinding {
                id: id.clone(),
                definition: definition.clone(),
                graph: None,
            }
        } else {
            let id = CharacterStyleId(self.bank.mint());
            self.bank
                .characters
                .insert(id.0.key, (id.clone(), source.definition.clone()));
            CharacterStyleBinding {
                id,
                definition: source.definition.clone(),
                graph: None,
            }
        };
        self.bank.note_character_origin(&source.id, &binding.id);
        self.characters.push((source.clone(), binding.clone()));
        binding
    }
    fn paragraph(&mut self, source: &ParagraphStyleBinding) -> ParagraphStyleBinding {
        if let Some((_, binding)) = self.paragraphs.iter().find(|(old, _)| old.memo_eq(source)) {
            return binding.clone();
        }
        if let Some(graph) = &source.graph {
            let (paragraphs, _) = self.graph(graph, StyleGraphRoot::Paragraph(&source.id));
            let binding = self.bank.paragraph_binding(&paragraphs[&source.id.0.key]);
            self.paragraphs.push((source.clone(), binding.clone()));
            return binding;
        }
        if let Some((_, adopted)) = self.paragraphs.iter().find(|(old, _)| old.memo_eq(source)) {
            return adopted.clone();
        }
        let mut native = source.clone();
        let mut raw = native.definition.as_ref().clone();
        self.props(&mut raw.paragraph);
        native.definition = Arc::new(raw);
        let source = &native;
        let exact_id = self
            .bank
            .paragraphs
            .get(&source.id.0.key)
            .filter(|(id, definition)| {
                id == &source.id
                    && !self.bank.paragraph_relations.contains_key(&id.0.key)
                    && definition.as_ref().memo_eq(source.definition())
            });
        let binding = if let Some((id, definition)) = exact_id {
            ParagraphStyleBinding {
                id: id.clone(),
                definition: definition.clone(),
                graph: None,
            }
        } else if let Some((id, definition)) =
            self.bank.paragraphs.values().find(|(id, definition)| {
                !self.bank.paragraph_relations.contains_key(&id.0.key)
                    && definition.as_ref().memo_eq(source.definition())
            })
        {
            ParagraphStyleBinding {
                id: id.clone(),
                definition: definition.clone(),
                graph: None,
            }
        } else {
            let id = ParagraphStyleId(self.bank.mint());
            self.bank
                .paragraphs
                .insert(id.0.key, (id.clone(), source.definition.clone()));
            ParagraphStyleBinding {
                id,
                definition: source.definition.clone(),
                graph: None,
            }
        };
        self.bank.note_paragraph_origin(&source.id, &binding.id);
        self.paragraphs.push((source.clone(), binding.clone()));
        binding
    }
    pub(in crate::rich_doc) fn props(&mut self, props: &mut ParagraphProps) {
        if let Some(source) = props.list_instance {
            if let Some((_, definition)) = self.list_sources.iter().find(|(id, _)| *id == source) {
                props.list_instance = Some(self.lists.adopt_definition(source, definition));
                return;
            }
        }
        self.lists.props(props);
    }
    pub(in crate::rich_doc) fn run(&mut self, raw: &RichStyle) -> RichStyle {
        let mut value = raw.clone();
        value.named_style = raw
            .named_style
            .as_ref()
            .map(|binding| self.character(binding));
        value.default_context = raw
            .default_context
            .as_ref()
            .map(|context| context.adopted(&mut self.lists));
        value
    }
    pub(in crate::rich_doc) fn formatting(
        &mut self,
        raw: &ParagraphFormatting,
    ) -> ParagraphFormatting {
        let mut value = raw.clone();
        value.document_defaults = raw
            .document_defaults
            .as_ref()
            .or_else(|| {
                raw.named_style
                    .as_ref()
                    .and_then(|binding| binding.graph.as_ref()?.paragraph_defaults.as_ref())
            })
            .map(|binding| binding.adopted(&mut self.lists))
            .or_else(|| self.bank.defaults_binding());
        value.named_style = raw
            .named_style
            .as_ref()
            .map(|binding| self.paragraph(binding));
        value
    }
    pub(in crate::rich_doc) fn text(&mut self, text: &mut StyledString) {
        // current_styles includes the empty insertion sentinel, without
        // looking into internal Undo snapshots or opaque object payloads.
        let bindings: Vec<_> = text
            .current_styles()
            .filter_map(|raw| raw.named_style.clone())
            .collect();
        for binding in bindings {
            self.character(&binding);
        }
        let contexts: Vec<_> = text
            .current_styles()
            .filter_map(|raw| raw.default_context.clone())
            .collect();
        let contexts: Vec<_> = contexts
            .into_iter()
            .map(|source| {
                let adopted = source.adopted(&mut self.lists);
                (source, adopted)
            })
            .collect();
        text.map_current_styles(&|raw| {
            let mut value = raw.clone();
            value.default_context = raw.default_context.as_ref().map(|source| {
                contexts
                    .iter()
                    .find(|(old, _)| old.memo_eq(source))
                    .expect("collected context")
                    .1
                    .clone()
            });
            value.named_style = raw.named_style.as_ref().map(|binding| {
                self.characters
                    .iter()
                    .find(|(source, _)| source.memo_eq(binding))
                    .expect("every current binding was collected")
                    .1
                    .clone()
            });
            value
        });
    }
    pub(in crate::rich_doc) fn cell(&mut self, cell: &mut StyledParagraphCell) {
        for paragraph in &mut cell.paras {
            self.props(&mut paragraph.props);
            self.text(&mut paragraph.text);
            paragraph.formatting = self.formatting(&paragraph.formatting);
        }
    }
    fn table(&mut self, source: &TableStyleBinding) -> TableStyleBinding {
        if let Some((_, value)) = self.tables.iter().find(|(old, _)| old.memo_eq(source)) {
            return value.clone();
        }
        let mut native = source.clone();
        if let Some(graph) = &source.graph {
            let mut graph = (**graph).clone();
            for (_, raw) in graph.tables.values_mut() {
                for rule in &mut Arc::make_mut(raw).rules {
                    if let Some(text) = &mut rule.text {
                        self.props(&mut text.paragraph.paragraph);
                    }
                }
            }
            native = graph.table_binding(source.id());
        }
        let value = self.bank.adopt_table_binding(&native);
        self.tables.push((source.clone(), value.clone()));
        value
    }
    pub(in crate::rich_doc) fn block(&mut self, block: &mut DocBlock) {
        match block {
            DocBlock::Paragraph(paragraph) => {
                self.props(&mut paragraph.props);
                self.text(paragraph.text.edit());
                paragraph.formatting = self.formatting(&paragraph.formatting);
            }
            DocBlock::Table(table) => {
                table.paragraph_defaults = table
                    .paragraph_defaults
                    .as_ref()
                    .map(|binding| binding.adopted(&mut self.lists))
                    .or_else(|| self.bank.defaults_binding());
                table.style_binding = table
                    .style_binding
                    .as_ref()
                    .map(|binding| self.table(binding));
                for (address, mut cell) in table.grid.occupied_cells() {
                    self.cell(&mut cell);
                    table.grid.set_cell(address, cell);
                }
            }
            _ => {}
        }
    }
    pub(in crate::rich_doc) fn clip(&mut self, slice: &mut DocClipSlice) {
        self.list_sources = slice.list_definitions.clone();
        // Object-only and structural placeholder runs are inert on paste.
        // Import only run definitions that the existing splice actually uses.
        let reached: Vec<_> = slice
            .runs
            .iter()
            .enumerate()
            .filter_map(|(index, (lo, hi, _))| {
                slice
                    .text
                    .char_indices()
                    .any(|(offset, ch)| {
                        offset >= *lo
                            && offset < *hi
                            && ch != '\n'
                            && !slice
                                .atomics
                                .iter()
                                .any(|(range, _)| range.contains(&offset))
                            && !(ch == OBJECT_REPLACEMENT
                                && slice.objects.iter().any(|(byte, _)| *byte == offset))
                    })
                    .then_some(index)
            })
            .collect();
        for index in reached {
            slice.runs[index].2 = self.run(&slice.runs[index].2);
        }
        if slice.restore_paragraphs {
            for (_, props, formatting) in &mut slice.paragraphs {
                self.props(props);
                *formatting = self.formatting(formatting);
            }
        }
        for (_, block) in &mut slice.atomics {
            self.block(block);
        }
        for region in &mut slice.section_regions {
            for paragraph in &mut region.content {
                self.props(&mut paragraph.props);
                self.text(&mut paragraph.text);
                paragraph.formatting = self.formatting(&paragraph.formatting);
            }
        }
        for note in &mut slice.notes {
            for paragraph in &mut note.content {
                self.props(&mut paragraph.props);
                self.text(&mut paragraph.text);
                paragraph.formatting = self.formatting(&paragraph.formatting);
            }
        }
    }
    pub(in crate::rich_doc) fn commit(self, model: &mut RichDocModel) {
        model.styles = self.bank;
        model.lists = self.lists;
    }
}
