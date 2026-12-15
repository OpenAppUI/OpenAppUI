//! One correction resolver over the installed editor document and spell session.
use super::caret::EditDocument;
use crate::{correction_menu, spell_runner::SpellRunner};
use openapp_geo::space::{Committed, Point};
use openapp_paint::Paragraph as _;
use openapp_text::TextModel as _;
use std::{ops::Range, rc::Rc};
/// Native history owner; correction never stores a parallel text buffer.
pub(crate) trait SpellingDocument {
    fn spell_text(&self) -> String;
    fn spell_can_edit(&self) -> bool;
    fn spell_revision(&self) -> u64 {
        0
    }
    fn spell_replace(&self, range: Range<usize>, suggestion: &str);
}
pub(crate) fn misspelled_rows_at(
    document: Rc<dyn EditDocument>,
    pos: Point<Committed>,
    spell: &Rc<SpellRunner>,
    store: Option<correction_menu::SharedStore>,
) -> Option<correction_menu::SpellRows> {
    let provider = spell.provider()?;
    if !document.spelling().spell_can_edit() {
        return None;
    }
    let byte = document.rows_at(pos)?;
    let text = document.spelling().spell_text();
    let spans = spell.spans();
    let (word, range) = correction_menu::misspelled_word_at(&spans, byte, &text)?;
    let word = word.to_owned();
    let locale = spell.locale_at(range.start);
    let generation = spell.generation();
    let revision = document.spelling().spell_revision();
    let weak_spell = Rc::downgrade(spell);
    let suggestions = provider.suggestions(&word, &locale, correction_menu::MAX_SUGGESTIONS);
    let original = word.clone();
    let add_document = Rc::clone(&document);
    let ignore_document = Rc::clone(&document);
    let make_replace = Box::new(move |suggestion: String| {
        let document = Rc::clone(&document);
        let range = range.clone();
        let original = original.clone();
        let weak_spell = weak_spell.clone();
        Box::new(move || {
            let Some(spell) = weak_spell.upgrade() else {
                return;
            };
            if spell.generation() != generation
                || !spell.source_is_current()
                || document.spelling().spell_revision() != revision
            {
                return;
            }
            let owner = document.spelling();
            if !owner.spell_can_edit() {
                return;
            }
            let text = owner.spell_text();
            if text.get(range.clone()) != Some(original.as_str()) {
                return;
            }
            owner.spell_replace(range, &suggestion);
        }) as Box<dyn FnOnce()>
    });
    let (add_action, ignore_action) = correction_menu::dictionary_row_actions(
        store,
        locale,
        openapp_platform_services::spellcheck::spell_dictionary_actions(),
    );
    let add_action = add_action.map(|action| {
        let spell = Rc::clone(spell);
        Box::new(move |word| {
            if spell.generation() != generation
                || !spell.source_is_current()
                || add_document.spelling().spell_revision() != revision
            {
                return;
            }
            action(word);
            spell.dictionary_changed();
        }) as Box<dyn FnOnce(String)>
    });
    let ignore_action = ignore_action.map(|action| {
        let spell = Rc::clone(spell);
        Box::new(move |word| {
            if spell.generation() != generation
                || !spell.source_is_current()
                || ignore_document.spelling().spell_revision() != revision
            {
                return;
            }
            action(word);
            spell.dictionary_changed();
        }) as Box<dyn FnOnce(String)>
    });
    Some(correction_menu::SpellRows {
        word,
        suggestions,
        make_replace,
        add_action,
        ignore_action,
    })
}
impl<M: openapp_text::TextModel + 'static> SpellingDocument for super::ModelEditor<M> {
    fn spell_text(&self) -> String {
        self.model.borrow_untracked().full_text().into_owned()
    }
    fn spell_can_edit(&self) -> bool {
        !self.password && self.gate.permits_edit()
    }
    fn spell_replace(&self, range: Range<usize>, suggestion: &str) {
        let slot = self.caret.peek();
        let mut model = self.model.borrow_mut();
        let before = slot.as_ref().map_or_else(
            || model.byte_to_caret_pos(openapp_text::BytePos(range.start)),
            |caret| caret.peek_position(),
        );
        let end = model
            .replace_recording_caret(
                openapp_text::BytePos(range.start)..openapp_text::BytePos(range.end),
                suggestion,
                before,
            )
            .ok();
        let pos = end.map(|end| model.byte_to_caret_pos(end));
        drop(model);
        if let (Some(caret), Some(pos)) = (slot.as_ref(), pos) {
            caret.set_position(pos);
        }
        if end.is_some() {
            self.publish();
        }
    }
}
/// Code dictionaries see comments and quoted strings, preserving byte offsets.
/// Identifiers, punctuation and numeric tokens are blanked, including Unicode.
pub(crate) fn code_text(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = vec![b' '; bytes.len()];
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"//") || bytes[i] == b'#' {
            let end = bytes[i..]
                .iter()
                .position(|b| *b == b'\n')
                .map_or(bytes.len(), |n| i + n);
            out[i..end].copy_from_slice(&bytes[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let mut end = i + 2;
            let mut depth = 1;
            while end < bytes.len() && depth > 0 {
                if bytes[end..].starts_with(b"/*") {
                    depth += 1;
                    end += 2;
                } else if bytes[end..].starts_with(b"*/") {
                    depth -= 1;
                    end += 2;
                } else {
                    end += 1;
                }
            }
            out[i..end].copy_from_slice(&bytes[i..end]);
            i = end;
        } else if bytes[i] == b'\''
            && i > 0
            && matches!(bytes[i - 1], b'&' | b'<' | b',')
            && bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic)
        {
            // Rust lifetime punctuation is not a string opener. Keep its
            // identifier masked; subsequent quoted text still gets checked.
            i += 1;
        } else if matches!(bytes[i], b'"' | b'\'') {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else {
                    let closed = bytes[i] == quote;
                    i += 1;
                    if closed {
                        break;
                    }
                }
            }
            out[start..i].copy_from_slice(&bytes[start..i]);
        } else {
            if bytes[i] == b'\n' {
                out[i] = b'\n';
            }
            i += 1;
        }
    }
    String::from_utf8(out).expect("masked code retains complete UTF-8 spans")
}

pub(crate) trait SpellConfiguration: Sized {
    fn configure_spell(&mut self, config: crate::SpellcheckConfig);
}
pub(crate) fn configure<T: SpellConfiguration>(
    mut editor: T,
    config: impl Into<crate::SpellcheckConfig>,
) -> T {
    editor.configure_spell(config.into());
    editor
}
/// Prepared visible row: exact cached paragraph, its native origin and model byte range.
#[derive(Clone)]
pub(crate) struct SpellRow {
    pub(crate) range: Range<usize>,
    pub(crate) para: Rc<openapp_text::LaidOutParagraph>,
    pub(crate) origin: Point<Committed>,
    pub(crate) bounds: openapp_geo::space::Rect<Committed>,
}
pub(crate) fn byte_at(rows: &[SpellRow], point: Point<Committed>) -> Option<usize> {
    let row = rows.iter().find(|row| {
        point.y >= row.origin.y && point.y < row.origin.y + row.para.intrinsic_size().height
    })?;
    let local =
        Point::<openapp_geo::space::Local>::new(point.x - row.origin.x, point.y - row.origin.y);
    row.para
        .hit_test(local)
        .map(|byte| row.range.start + byte.min(row.range.len()))
}
pub(crate) fn row_damage(
    rows: &[SpellRow],
    before: &[openapp_text::MisspelledSpan],
    after: &[openapp_text::MisspelledSpan],
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Local>> {
    let mut rects = Vec::new();
    for row in rows {
        if !before
            .iter()
            .filter(|s| !after.contains(s))
            .chain(after.iter().filter(|s| !before.contains(s)))
            .any(|span| span.start < row.range.end && span.end > row.range.start)
        {
            continue;
        }
        let rect = openapp_geo::space::Rect::new(
            0.0,
            row.origin.y - row.bounds.origin.y,
            row.bounds.size.width,
            row.para.intrinsic_size().height,
        );
        if !rects.contains(&rect) {
            rects.push(rect);
        }
    }
    rects
}

/// The changed word rows in a cached paragraph, without a second shape.
pub(crate) fn paragraph_damage(
    para: &openapp_text::LaidOutParagraph,
    origin: Point<openapp_geo::space::Local>,
    before: &[openapp_text::MisspelledSpan],
    after: &[openapp_text::MisspelledSpan],
    display: impl Fn(usize) -> usize,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Local>> {
    let mut rects = Vec::new();
    for span in before
        .iter()
        .filter(|s| !after.contains(s))
        .chain(after.iter().filter(|s| !before.contains(s)))
    {
        let start = display(span.start).min(para.text_byte_len());
        let end = display(span.end).min(para.text_byte_len());
        if start >= end {
            continue;
        }
        for row in para.selection_rects(start..end) {
            let rect = openapp_geo::space::Rect::new(
                origin.x,
                origin.y + row.origin.y,
                para.intrinsic_size().width,
                row.size.height,
            );
            if !rects.contains(&rect) {
                rects.push(rect);
            }
        }
    }
    rects
}
pub(crate) fn mounted_damage(
    slot: &super::DocumentSlot,
) -> crate::spell_runner::SquiggleDamageMapper {
    let slot = Rc::clone(slot);
    Rc::new(move |before, after| {
        slot.borrow()
            .as_ref()
            .and_then(std::rc::Weak::upgrade)
            .map_or_else(Vec::new, |document| document.spell_damage(before, after))
    })
}

/// Project model-byte spelling spans onto the paragraph's displayed bytes.
/// Pending spell results can outlive an edit; clamp before requesting geometry.
pub(crate) fn display_ranges(
    spans: impl IntoIterator<Item = openapp_text::MisspelledSpan>,
    map: &openapp_text::DisplayMap,
    paragraph_len: usize,
) -> Vec<Range<usize>> {
    spans
        .into_iter()
        .filter_map(|span| {
            let start = map.to_display(span.start).min(paragraph_len);
            let end = map.to_display(span.end).min(paragraph_len);
            (start < end).then_some(start..end)
        })
        .collect()
}

/// Spell checks snapshot the model at an imperative edit boundary. Reading here
/// must not subscribe a caller's bound-value effect to future editor changes.
pub(crate) fn model_source<M: openapp_text::TextModel + 'static>(
    model: openapp_text::SharedTextModel<M>,
) -> Rc<dyn Fn() -> String> {
    Rc::new(move || model.borrow_untracked().full_text().into_owned())
}

/// Resolve the model editor's mounted document or build its detached geometry
/// adapter once. Menus snapshot the runner's current dictionary owner.
pub(crate) fn model_rows_at<M: openapp_text::TextModel + 'static>(
    actions: &super::ModelEditor<M>,
    point: openapp_geo::space::Point<openapp_geo::space::Committed>,
    factory: impl FnOnce(openapp_text::Caret) -> std::rc::Rc<dyn super::caret::EditDocument>,
) -> Option<crate::correction_menu::SpellRows> {
    let caret = actions.caret.peek().as_ref()?.clone();
    let mounted = actions
        .document_view
        .borrow()
        .as_ref()
        .and_then(std::rc::Weak::upgrade);
    let document = mounted.unwrap_or_else(|| factory(caret));
    misspelled_rows_at(document, point, &actions.spell, actions.spell.store())
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    use openapp_text::{DisplayFold, DisplayMap, MisspelledSpan};

    #[test]
    fn projection_maps_unicode_and_bounds_stale_spans_to_the_actual_paragraph() {
        let map = DisplayMap::new(
            "İ bad",
            DisplayFold::Case(openapp_style::TextTransform::Lowercase),
        );
        assert_eq!(
            display_ranges([MisspelledSpan { start: 3, end: 6 }], &map, 7),
            vec![4..7]
        );
        assert_eq!(
            display_ranges([MisspelledSpan { start: 3, end: 99 }], &map, 5),
            vec![4..5]
        );
        assert!(display_ranges(
            [
                MisspelledSpan {
                    start: 99,
                    end: 100
                },
                MisspelledSpan { start: 3, end: 3 },
                MisspelledSpan { start: 6, end: 3 },
            ],
            &map,
            7
        )
        .is_empty());
        assert!(display_ranges([MisspelledSpan { start: 0, end: 6 }], &map, 0).is_empty());
    }
}
