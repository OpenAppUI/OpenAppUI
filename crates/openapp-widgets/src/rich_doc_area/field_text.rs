//! Disposable field extension of the existing shared paragraph AX packer.
//! Frozen field labels join the same aggregate native source publication.
use super::*;
use openapp_widget::AxTextRunDirection;

/// Current catalog recipe, copied before preparing native source glyphs.
pub(super) fn current_labels() -> openapp_text::DocFieldLabels {
    openapp_text::DocFieldLabels::new(
        crate::bundled_i18n::tr!("doc-field-above").into_owned(),
        crate::bundled_i18n::tr!("doc-field-below").into_owned(),
        crate::bundled_i18n::tr!("doc-field-on-page").into_owned(),
    )
    .unwrap_or_default()
}

/// Capture while reading one immutable original source, BEFORE any app metadata
/// callback. This owns only immutable label/reason/native-availability metadata;
/// it carries no model, provider, current-read guard, cache or page-plan owner.
#[derive(Clone)]
pub(super) struct FieldTextValue {
    pub(super) text: String,
    pub(super) description: Option<String>,
    pub(super) activation: Option<u64>,
    native_geometry: bool,
}
impl FieldTextValue {
    pub(super) fn from_original(
        model: &RichDocModel,
        address: openapp_text::DocAddress,
        object: ObjectId,
        payload: &Rc<dyn Any>,
        fields: Option<&openapp_text::PreparedDocFields>,
        occurrence: Option<openapp_text::DocFieldOccurrence>,
    ) -> Option<Self> {
        model.field_at_address(address)?;
        let (actual, original) = model.object_at_address(address)?;
        if actual != object || !Rc::ptr_eq(&original, payload) {
            return None;
        }
        let prepared = fields
            .filter(|fields| fields.is_for_source(model))
            .and_then(|fields| fields.original_source_field(address, object, payload, occurrence));
        let value = prepared
            .as_ref()
            .map_or(openapp_text::DocFieldValue::ContextUnavailable, |field| {
                field.value()
            });
        let activation = model
            .field_reference_is_interactive(address)
            .then_some(object.raw());
        Some(Self {
            activation,
            text: prepared
                .as_ref()
                .map_or_else(|| value.label(), |field| field.label().to_owned()),
            description: value.accessibility_reason().map(str::to_owned),
            native_geometry: prepared
                .as_ref()
                .is_some_and(|field| field.paragraph().is_some()),
        })
    }
    /// Field metadata changes ONLY the displayed label/reason. Actual source
    /// placeholder/line/caret geometry stays in the existing shared run packer,
    /// using the SAME accepted body/cell/Region paragraph and typed placement.
    /// This preserves the atomic slot's leading/trailing caret even when its
    /// narrower printed digits align inside a wider monotone reservation.
    /// Unavailable native context strips all geometry instead of using an old
    /// slot or manufacturing a one-pixel placeholder for an unresolved label.
    pub(super) fn allows_geometry(&self) -> bool {
        self.native_geometry
    }
}

/// Split ONLY field placeholders inside already-carved shared row/bidi spans.
/// Existing caption packing, source character starts, words, selection reverse
/// mapping and heading membership consume these SAME spans. No AX run is
/// published here. Field runs use the unchanged common caption packer, their
/// immutable label/reason above, and version None in the actual publisher.
///
/// continues_line links a run TO ITS PREDECESSOR. The first split keeps the
/// shared carver's flag; every later split joins that same actual native row.
pub(super) fn isolate_field_spans(
    text: &str,
    spans: Vec<crate::text_ax::AxRunSpan>,
    field_bytes: &[usize],
) -> Option<Vec<crate::text_ax::AxRunSpan>> {
    let mut fields = field_bytes.to_vec();
    fields.sort_unstable();
    if fields.windows(2).any(|pair| pair[0] == pair[1]) {
        return None;
    }
    let replacement = OBJECT_REPLACEMENT.len_utf8();
    for &byte in &fields {
        if !text.get(byte..)?.starts_with(OBJECT_REPLACEMENT) {
            return None;
        }
    }
    let mut out = Vec::new();
    let mut covered = vec![false; fields.len()];
    for span in spans {
        let (start, end) = span.range;
        if start > end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            return None;
        }
        // Native bidi spans need not arrive in source order. Locate only
        // this span's original fields without rescanning all paragraph fields.
        let first = fields.partition_point(|byte| *byte < start);
        let after = fields.partition_point(|byte| *byte < end);
        let local = &fields[first..after];
        if local.is_empty() {
            out.push(span);
            continue;
        }
        let mut at = start;
        let mut continues_line = span.continues_line;
        for (index, &byte) in local.iter().enumerate() {
            if std::mem::replace(&mut covered[first + index], true) {
                return None;
            }
            let after = byte.checked_add(replacement)?;
            if after > end || byte < at {
                return None;
            }
            if at < byte {
                out.push(crate::text_ax::AxRunSpan {
                    range: (at, byte),
                    rtl: span.rtl,
                    continues_line,
                });
                continues_line = true;
            }
            out.push(crate::text_ax::AxRunSpan {
                range: (byte, after),
                rtl: span.rtl,
                continues_line,
            });
            continues_line = true;
            at = after;
        }
        if at < end {
            out.push(crate::text_ax::AxRunSpan {
                range: (at, end),
                rtl: span.rtl,
                continues_line,
            });
        }
    }
    covered
        .into_iter()
        .all(std::convert::identity)
        .then_some(out)
}

/// Ephemeral immutable original-object facts for the SAME existing AX packer.
#[derive(Clone)]
pub(super) struct ObjectTextInput {
    pub(super) byte: usize,
    pub(super) payload: Rc<dyn Any>,
    pub(super) field: Option<FieldTextValue>,
}
pub(super) fn object_descriptions(
    objects: &[ObjectTextInput],
    renderer: Option<&dyn DocObjectRenderer>,
) -> Vec<(usize, String)> {
    objects
        .iter()
        .map(|object| {
            (
                object.byte,
                object.field.as_ref().map_or_else(
                    || object_alt_text(renderer, &object.payload),
                    |field| field.text.clone(),
                ),
            )
        })
        .collect()
}
/// Freeze sparse original cell paragraph addresses, including UTF-8/newline
/// prefixes, while the original model is borrowed; metadata runs later.
pub(super) fn cell_objects(
    model: &RichDocModel,
    block: usize,
    addr: CellAddr,
    cell: &openapp_text::StyledParagraphCell,
    fields: Option<&openapp_text::PreparedDocFields>,
    occurrence: Option<openapp_text::DocFieldOccurrence>,
) -> Option<Vec<ObjectTextInput>> {
    let mut objects = Vec::new();
    let mut start = 0usize;
    for paragraph in &cell.paras {
        for (object, pos, payload) in paragraph.text.objects() {
            let byte = start.checked_add(pos.0)?;
            let address = model.address_of(openapp_text::ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(block, addr.row, addr.col, BytePos(byte)),
                affinity: openapp_text::Affinity::Downstream,
            })?;
            let field =
                FieldTextValue::from_original(model, address, object, &payload, fields, occurrence);
            objects.push(ObjectTextInput {
                byte,
                payload,
                field,
            });
        }
        start = start
            .checked_add(paragraph.text.as_str().len())?
            .checked_add(1)?;
    }
    Some(objects)
}

/// Final AX packaging after source and geometry borrows have been released.
/// Body and cell publishers keep their own source addressing and row maps.
pub(super) fn package_run(
    source: &str,
    objects: &[ObjectTextInput],
    descriptions: &[(usize, String)],
    span: &crate::text_ax::AxRunSpan,
    geometry: Option<([f32; 4], Vec<f32>, Vec<f32>)>,
) -> openapp_a11y::AxTextRun {
    let field = objects
        .iter()
        .find(|object| object.byte == span.range.0)
        .and_then(|object| object.field.as_ref());
    let geometry = geometry.filter(|_| field.is_none_or(FieldTextValue::allows_geometry));
    let text = &source[span.range.0..span.range.1];
    let boundaries = crate::text_ax::character_starts(text);
    let captions: Vec<_> = descriptions
        .iter()
        .filter(|(byte, _)| span.range.0 <= *byte && *byte < span.range.1)
        .map(|(byte, text)| (byte - span.range.0, text.clone()))
        .collect();
    let (text, lengths) = if captions.is_empty() {
        (
            text.to_owned(),
            crate::text_ax::character_lengths(text, &boundaries),
        )
    } else {
        build_ax_text_with_objects(text, &boundaries, &captions)
    };
    let (bounds, positions, widths) = geometry
        .map_or((None, None, None), |(bounds, positions, widths)| {
            (Some(bounds), Some(positions), Some(widths))
        });
    openapp_a11y::AxTextRun::new(text, lengths)
        .with_activation(field.and_then(|field| field.activation))
        .with_layout_direction(if span.rtl {
            openapp_geo::LayoutDirection::Rtl
        } else {
            openapp_geo::LayoutDirection::Ltr
        })
        .with_continues_line(span.continues_line)
        .with_word_starts(crate::text_ax::run_word_starts_in(
            source,
            span.range,
            &boundaries,
        ))
        .with_bounds(bounds)
        .with_character_positions(positions)
        .with_character_widths(widths)
        .with_description(field.and_then(|field| field.description.clone()))
}

#[cfg(test)]
mod packaging_tests {
    use super::*;
    #[test]
    fn field_caption_packaging_preserves_semantics_and_suppresses_unavailable_geometry() {
        let text = "é\u{fffc}🙂";
        let objects = vec![ObjectTextInput {
            byte: 2,
            payload: Rc::new(()),
            field: Some(FieldTextValue {
                text: "Page unavailable".into(),
                description: Some("missing context".into()),
                activation: Some(17),
                native_geometry: false,
            }),
        }];
        let descriptions = object_descriptions(&objects, None);
        let span = crate::text_ax::AxRunSpan {
            range: (2, 5),
            rtl: true,
            continues_line: true,
        };
        let run = package_run(
            text,
            &objects,
            &descriptions,
            &span,
            Some(([1.0, 2.0, 3.0, 4.0], vec![0.0], vec![3.0])),
        );
        assert_eq!(run.text, "Page unavailable");
        assert_eq!(
            run.character_lengths
                .iter()
                .map(|length| *length as usize)
                .sum::<usize>(),
            run.text.len()
        );
        assert_eq!(run.activation, Some(17));
        assert_eq!(run.description.as_deref(), Some("missing context"));
        assert!(run.continues_line);
        assert_eq!(run.bounds, None);
        assert_eq!(run.character_positions, None);
        let ordinary = crate::text_ax::AxRunSpan {
            range: (5, text.len()),
            rtl: false,
            continues_line: true,
        };
        let run = package_run(
            text,
            &objects,
            &descriptions,
            &ordinary,
            Some(([2.0, 3.0, 5.0, 6.0], vec![0.0], vec![5.0])),
        );
        assert_eq!(run.text, "🙂");
        assert_eq!(run.character_lengths, vec![4]);
        assert_eq!(run.bounds, Some([2.0, 3.0, 5.0, 6.0]));
        assert_eq!(run.activation, None);
    }
}
