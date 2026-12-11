//! Validated immutable original scalar source; no editable sidecar or history.
use super::*;
/// Immutable original text, raw run/default attributes and ordinary objects.
/// Constructing validates the complete scalar partition before minting any IDs.
/// Captures retain IDs; authored native copies use the existing fresh-ID route.
#[derive(Clone, Debug)]
pub struct StyledSource {
    pub(super) text: String,
    pub(super) runs: Vec<StyleRun>,
    pub(super) default_style: RichStyle,
    pub(super) objects: Vec<ObjectEntry>,
}
/// Invalid source is refused as a whole, before a model or object ID is created.
/// Construction checks the complete scalar run partition and unique object
/// locations, so rejected authored input cannot partially publish source or IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyledSourceError {
    /// Runs do not form a complete nonempty scalar-aligned partition.
    InvalidRuns,
    /// Object locations are repeated or do not name original U+FFFC scalars.
    InvalidObjects,
}
impl std::fmt::Display for StyledSourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidRuns => "styled source runs must form a complete scalar-aligned partition",
            Self::InvalidObjects => {
                "styled source object positions must uniquely name original replacement characters"
            }
        })
    }
}
impl std::error::Error for StyledSourceError {}

impl StyledSource {
    /// Validate raw scalar source and payload positions without grapheme snapping.
    /// `runs` must cover all text in order; equal adjacent attributes may coalesce.
    /// Payload positions must be unique and increasing. No Unicode normalization,
    /// locale policy, codec interpretation or source history is introduced.
    pub fn try_new(
        text: String,
        runs: Vec<(Range<BytePos>, RichStyle)>,
        default_style: RichStyle,
        objects: Vec<(BytePos, Rc<dyn Any>)>,
    ) -> Result<Self, StyledSourceError> {
        let mut end = 0;
        let mut raw = Vec::with_capacity(runs.len());
        for (range, style) in runs {
            if range.start.0 != end
                || range.end <= range.start
                || range.end.0 > text.len()
                || !text.is_char_boundary(range.start.0)
                || !text.is_char_boundary(range.end.0)
            {
                return Err(StyledSourceError::InvalidRuns);
            }
            raw.push(StyleRun {
                len: range.end.0 - range.start.0,
                style,
            });
            end = range.end.0;
        }
        if end != text.len() {
            return Err(StyledSourceError::InvalidRuns);
        }
        let mut previous = None;
        for (pos, _) in &objects {
            if previous.is_some_and(|old| old >= *pos)
                || text.get(pos.0..).and_then(|tail| tail.chars().next())
                    != Some(OBJECT_REPLACEMENT)
            {
                return Err(StyledSourceError::InvalidObjects);
            }
            previous = Some(*pos);
        }
        Ok(Self {
            text,
            runs: raw,
            default_style,
            objects: objects
                .into_iter()
                .map(|(pos, payload)| ObjectEntry {
                    id: mint_object_id(),
                    pos: pos.0,
                    version: 0,
                    payload,
                })
                .collect(),
        })
    }
    /// Verbatim original UTF-8 source, never a normalized or painted projection.
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Raw default attributes used where this source has no covering run.
    pub fn default_style(&self) -> &RichStyle {
        &self.default_style
    }
    /// Original scalar-aligned run partition, retaining named/direct/default intent.
    pub fn runs(&self) -> impl Iterator<Item = (Range<BytePos>, &RichStyle)> {
        let mut at = 0;
        self.runs.iter().map(move |run| {
            let start = at;
            at += run.len;
            (BytePos(start)..BytePos(at), &run.style)
        })
    }
    /// Original IDs and opaque payloads, independently of their painted labels.
    pub fn objects(&self) -> impl Iterator<Item = (ObjectId, BytePos, Rc<dyn Any>)> + '_ {
        self.objects
            .iter()
            .map(|object| (object.id, BytePos(object.pos), Rc::clone(&object.payload)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn original() -> StyledString {
        let base = RichStyle {
            italic: true,
            ..RichStyle::plain()
        };
        let mark = RichStyle {
            underline: true,
            ..RichStyle::plain()
        };
        StyledString::from_source(
            StyledSource::try_new(
                "e\u{301}".into(),
                vec![
                    (BytePos(0)..BytePos(1), base),
                    (BytePos(1)..BytePos(3), mark),
                ],
                RichStyle::plain(),
                vec![],
            )
            .unwrap(),
        )
    }
    fn raw(s: &StyledString) -> Vec<(Range<BytePos>, RichStyle)> {
        s.capture_source()
            .runs()
            .map(|(range, style)| (range, style.clone()))
            .collect()
    }
    #[test]
    fn g264_source_capture_keeps_scalar_styles_while_editing_view_remains_grapheme_aligned() {
        let mut s = original();
        let before = raw(&s);
        assert_eq!(before.len(), 2);
        assert_eq!(before[1].0, BytePos(1)..BytePos(3));
        assert!(before[1].1.underline);
        let projected: Vec<_> = s.runs_in(BytePos(0)..s.len()).collect();
        assert_eq!(projected.len(), 1);
        assert_eq!(projected[0].0, BytePos(0)..BytePos(3));
        assert!(projected[0].1.italic);
        assert!(!projected[0].1.underline);
        s.replace_styled(s.len()..s.len(), "x", RichStyle::plain());
        assert_eq!(&raw(&s)[..2], before.as_slice());
        assert!(s.undo().is_some());
        assert_eq!(raw(&s), before);
        assert!(s.redo().is_some());
        assert_eq!(&raw(&s)[..2], before.as_slice());
    }
    #[test]
    fn g264_interactive_range_formatting_still_covers_a_complete_grapheme() {
        let mut s = original();
        let bold = RichStyle {
            bold: true,
            ..RichStyle::plain()
        };
        s.set_style(BytePos(1)..BytePos(3), bold.clone());
        assert_eq!(raw(&s), vec![(BytePos(0)..BytePos(3), bold)]);
        assert!(s.undo().is_some());
        assert_eq!(raw(&s), raw(&original()));
        let mut ordinary = StyledString::with_text(
            "e",
            RichStyle {
                italic: true,
                ..RichStyle::plain()
            },
        );
        ordinary.replace_styled(
            ordinary.len()..ordinary.len(),
            "\u{301}",
            RichStyle {
                underline: true,
                ..RichStyle::plain()
            },
        );
        assert_eq!(raw(&ordinary).len(), 1);
        assert!(raw(&ordinary)[0].1.italic);
    }
    #[test]
    fn g264_source_import_rejects_invalid_partitions_and_object_positions_before_acceptance() {
        let plain = RichStyle::plain();
        assert_eq!(
            StyledSource::try_new(
                "é".into(),
                vec![
                    (BytePos(0)..BytePos(1), plain.clone()),
                    (BytePos(1)..BytePos(2), plain.clone())
                ],
                plain.clone(),
                vec![]
            )
            .unwrap_err(),
            StyledSourceError::InvalidRuns
        );
        assert_eq!(
            StyledSource::try_new("x".into(), vec![], plain.clone(), vec![]).unwrap_err(),
            StyledSourceError::InvalidRuns
        );
        assert_eq!(
            StyledSource::try_new(
                "x".into(),
                vec![(BytePos(0)..BytePos(1), plain.clone())],
                plain.clone(),
                vec![(BytePos(0), Rc::new(1_u32))]
            )
            .unwrap_err(),
            StyledSourceError::InvalidObjects
        );
    }
    #[test]
    fn g264_source_copy_and_case_splice_do_not_project_away_the_original_mark_run() {
        let mut s = original();
        let before = raw(&s);
        let fragment = s.source_fragment(BytePos(0)..s.len());
        assert_eq!(raw(&fragment), before);
        s.apply_case_splices(&[(BytePos(0)..BytePos(1), "E".into(), before[0].1.clone())]);
        assert_eq!(s.as_str(), "E\u{301}");
        assert_eq!(raw(&s), before);
        let copy = StyledString::from_source(s.capture_source());
        assert_eq!(raw(&copy), before);
    }
    #[test]
    fn g264_source_splice_keeps_original_object_measure_version_and_raw_cluster_styles() {
        let mut source = original();
        let id = source.insert_object(source.len(), Rc::new(13_u32));
        assert!(source.touch_object(id));
        let version = source.object_version(id).unwrap();
        source.insert_source_styled(BytePos(0), "x", RichStyle::plain());
        assert_eq!(source.object_version(id), Some(version));
        assert_eq!(source.objects().next().unwrap().0, id);
        let mark = RichStyle {
            underline: true,
            ..RichStyle::plain()
        };
        assert_eq!(
            source
                .source_runs_in(BytePos(2)..BytePos(4))
                .collect::<Vec<_>>(),
            vec![(BytePos(2)..BytePos(4), &mark)]
        );
    }
}
