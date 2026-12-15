//! Immutable custom paragraph tab stops in logical inline coordinates.

/// Field anchor placed at a tab stop, measured in the paragraph direction.
/// The field may align by its leading edge, center, trailing edge or an explicit decimal separator
/// without changing the original text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabAlignment {
    /// Start of the field.
    #[default]
    Leading,
    /// Center of the field's native advance.
    Center,
    /// End of the field.
    Trailing,
    /// Center of this explicit decimal separator; field end if absent.
    /// Callers select the separator for their document locale.
    Decimal(char),
}
/// Nontext decoration across the native tab gap.
/// Dots, dashes and lines fill the measured gap visually; they do not insert characters or alter
/// source byte offsets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabLeader {
    /// No decoration.
    #[default]
    None,
    /// Round dots.
    Dots,
    /// Short dashes.
    Dashes,
    /// Continuous underline.
    Line,
}
/// One authored stop measured from each native row's logical starting edge.
/// Its position, alignment and optional leader are authored together and consumed by the common
/// native paragraph preparer.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TabStop {
    /// Finite positive distance in logical pixels.
    pub position: f32,
    /// Field anchor to align at this position.
    pub alignment: TabAlignment,
    /// Decoration spanning the tab gap, without adding source characters.
    pub leader: TabLeader,
}

impl TabStop {
    /// A leading-aligned tab stop at `position` logical pixels with no leader.
    pub fn new(position: f32) -> Self {
        Self {
            position,
            alignment: TabAlignment::default(),
            leader: TabLeader::default(),
        }
    }

    /// This value with [`Self::alignment`] set to `alignment`.
    #[must_use]
    pub fn with_alignment(mut self, alignment: TabAlignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// This value with [`Self::leader`] set to `leader`.
    #[must_use]
    pub fn with_leader(mut self, leader: TabLeader) -> Self {
        self.leader = leader;
        self
    }
}
/// One authored modification to an inherited native tab ruler. Invalid positions
/// use the same finite-positive admission as complete rulers and are dropped.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum ParagraphTabEdit {
    /// Add or replace the stop at exactly this logical coordinate.
    Set(TabStop),
    /// Suppress a parent's stop, including a stop added by a later bank update.
    Clear(f32),
}
#[derive(Debug, Clone, PartialEq)]
enum TabSource {
    Complete {
        stops: Vec<TabStop>,
        interval: Option<f32>,
    },
    Overlay {
        edits: Vec<ParagraphTabEdit>,
        interval: Option<f32>,
    },
}
/// One tagged authored tab source: a complete ruler or additive instructions.
/// Native layout receives only its resolved complete ruler; persistence can
/// distinguish an empty owned ruler from an empty inheriting overlay.
#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphTabs {
    source: TabSource,
}
impl Default for ParagraphTabs {
    fn default() -> Self {
        Self::ordinary()
    }
}
impl ParagraphTabs {
    pub(crate) const fn ordinary() -> Self {
        Self {
            source: TabSource::Complete {
                stops: Vec::new(),
                interval: None,
            },
        }
    }
    /// Construct an additive ruler source. Last operation at an exact coordinate
    /// wins. None inherits the interval; no implicit 48px interval is authored.
    pub fn overlay(
        edits: impl IntoIterator<Item = ParagraphTabEdit>,
        interval: Option<f32>,
    ) -> Self {
        let mut normalized: Vec<ParagraphTabEdit> = Vec::new();
        for edit in edits {
            let edit = match edit {
                ParagraphTabEdit::Set(stop) => {
                    let ruler = Self::new([stop], None);
                    let Some(stop) = ruler.stops().first().copied() else {
                        continue;
                    };
                    ParagraphTabEdit::Set(stop)
                }
                ParagraphTabEdit::Clear(position) if position.is_finite() && position > 0.0 => {
                    ParagraphTabEdit::Clear(position)
                }
                ParagraphTabEdit::Clear(_) => continue,
            };
            normalized.retain(|old| old.position() != edit.position());
            normalized.push(edit);
        }
        normalized.sort_by(|a, b| a.position().total_cmp(&b.position()));
        Self {
            source: TabSource::Overlay {
                edits: normalized,
                interval: crate::finite_positive_tab_width(interval),
            },
        }
    }
    /// Authored additive instructions; None means a complete replacement ruler.
    pub fn overlay_edits(&self) -> Option<&[ParagraphTabEdit]> {
        match &self.source {
            TabSource::Overlay { edits, .. } => Some(edits),
            TabSource::Complete { .. } => None,
        }
    }
    /// Resolve this authored source above an already resolved native parent.
    /// Clear tombstones remain in this source, never in the concrete output.
    pub fn resolved_over(&self, parent: &Self) -> Self {
        match &self.source {
            TabSource::Complete { .. } => self.clone(),
            TabSource::Overlay { edits, interval } => {
                let mut stops = parent.stops().to_vec();
                for edit in edits {
                    stops.retain(|stop| stop.position != edit.position());
                    if let ParagraphTabEdit::Set(stop) = edit {
                        stops.push(*stop);
                    }
                }
                Self::new(stops, interval.or(parent.interval()))
            }
        }
    }
    /// Construct a normalized ruler. A custom ruler falls back to a 48 px
    /// interval after its last stop unless an explicit interval is supplied.
    pub fn new(stops: impl IntoIterator<Item = TabStop>, interval: Option<f32>) -> Self {
        let mut stops: Vec<_> = stops
            .into_iter()
            .filter(|s| s.position.is_finite() && s.position > 0.0)
            .map(|mut s| {
                if matches!(s.alignment, TabAlignment::Decimal('\t' | '\n' | '\r')) {
                    s.alignment = TabAlignment::Decimal('.');
                }
                s
            })
            .collect();
        stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        let mut normalized: Vec<TabStop> = Vec::with_capacity(stops.len());
        for stop in stops {
            if normalized
                .last()
                .is_some_and(|s| s.position == stop.position)
            {
                normalized.pop();
            }
            normalized.push(stop);
        }
        Self {
            source: TabSource::Complete {
                stops: normalized,
                interval: crate::finite_positive_tab_width(interval),
            },
        }
    }
    /// Sorted stops of a complete ruler. For overlay sources this is empty;
    /// persist `overlay_edits` instead, or resolve against the parent first.
    pub fn stops(&self) -> &[TabStop] {
        match &self.source {
            TabSource::Complete { stops, .. } => stops,
            TabSource::Overlay { .. } => &[],
        }
    }
    /// Authored fallback interval, before the custom-ruler default is applied.
    pub fn interval(&self) -> Option<f32> {
        match &self.source {
            TabSource::Complete { interval, .. } | TabSource::Overlay { interval, .. } => *interval,
        }
    }
    /// Whether this ruler engages actual tab placement.
    pub fn is_engaged(&self) -> bool {
        !self.stops().is_empty() || self.interval().is_some()
    }
    #[cfg(any(feature = "skia", test))]
    pub(crate) fn fallback_interval(&self) -> f32 {
        self.interval().unwrap_or(48.0)
    }

    /// Evaluate each candidate anchor exactly once. A field that would start
    /// behind the current pen advances to the next stop instead of overlapping
    /// preceding content. Fallback arithmetic uses f64 and stays finite even
    /// for tiny intervals and very large finite paragraph coordinates.
    #[cfg(any(feature = "skia", test))]
    pub(crate) fn resolve(
        &self,
        pen: f32,
        anchor: impl Fn(TabAlignment) -> f32,
    ) -> (f32, TabLeader) {
        let pen = if pen.is_finite() {
            f64::from(pen.max(0.0))
        } else {
            0.0
        };
        for stop in self.stops() {
            let start = f64::from(stop.position) - f64::from(anchor(stop.alignment).max(0.0));
            if start > pen + 0.0001 {
                return (((start - pen).min(f64::from(f32::MAX))) as f32, stop.leader);
            }
        }
        let interval = f64::from(self.fallback_interval());
        let origin = self.stops().last().map_or(0.0, |s| f64::from(s.position));
        let next = origin + (((pen - origin).max(0.0) / interval).floor() + 1.0) * interval;
        (
            ((next - pen).max(interval * 0.0001).min(f64::from(f32::MAX))) as f32,
            TabLeader::None,
        )
    }
}
openapp_geo::reflexive_eq!(TabAlignment);
openapp_geo::reflexive_eq!(TabLeader);
openapp_geo::memo_eq_fields!(TabStop {
    position,
    alignment,
    leader
});
impl ParagraphTabEdit {
    fn position(self) -> f32 {
        match self {
            Self::Set(stop) => stop.position,
            Self::Clear(position) => position,
        }
    }
}
impl openapp_geo::MemoEq for ParagraphTabEdit {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Set(a), Self::Set(b)) => openapp_geo::MemoEq::memo_eq(a, b),
            (Self::Clear(a), Self::Clear(b)) => openapp_geo::MemoEq::memo_eq(a, b),
            _ => false,
        }
    }
}
impl openapp_geo::MemoEq for TabSource {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Complete {
                    stops: a,
                    interval: x,
                },
                Self::Complete {
                    stops: b,
                    interval: y,
                },
            ) => a.memo_eq(b) && x.memo_eq(y),
            (
                Self::Overlay {
                    edits: a,
                    interval: x,
                },
                Self::Overlay {
                    edits: b,
                    interval: y,
                },
            ) => a.memo_eq(b) && x.memo_eq(y),
            _ => false,
        }
    }
}
openapp_geo::memo_eq_fields!(ParagraphTabs { source });

#[cfg(test)]
mod tests {
    use super::*;
    fn stop(position: f32, alignment: TabAlignment) -> TabStop {
        TabStop {
            position,
            alignment,
            leader: TabLeader::Dots,
        }
    }
    #[test]
    fn normalization_drops_invalid_stops_and_last_duplicate_wins() {
        let tabs = ParagraphTabs::new(
            [
                stop(80.0, TabAlignment::Leading),
                stop(f32::NAN, TabAlignment::Leading),
                stop(-1.0, TabAlignment::Leading),
                stop(40.0, TabAlignment::Leading),
                stop(80.0, TabAlignment::Trailing),
            ],
            None,
        );
        assert_eq!(
            tabs.stops().iter().map(|s| s.position).collect::<Vec<_>>(),
            [40.0, 80.0]
        );
        assert_eq!(tabs.stops()[1].alignment, TabAlignment::Trailing);
        assert!(!ParagraphTabs::new([], Some(f32::INFINITY)).is_engaged());
    }
    #[test]
    fn aligned_fields_advance_past_stops_that_would_overlap() {
        let tabs = ParagraphTabs::new(
            [
                stop(40.0, TabAlignment::Trailing),
                stop(80.0, TabAlignment::Center),
            ],
            None,
        );
        assert_eq!(
            tabs.resolve(30.0, |a| if a == TabAlignment::Trailing {
                20.0
            } else {
                10.0
            }),
            (40.0, TabLeader::Dots)
        );
        assert_eq!(tabs.resolve(80.0, |_| 0.0), (48.0, TabLeader::None));
    }
    #[test]
    fn fallback_terminates_at_extreme_finite_distances_and_intervals() {
        for interval in [f32::MIN_POSITIVE, f32::from_bits(1), 48.0, f32::MAX] {
            let tabs = ParagraphTabs::new([], Some(interval));
            for pen in [0.0, 1.0, 10000.0, f32::MAX] {
                let (gap, _) = tabs.resolve(pen, |_| 0.0);
                assert!(gap.is_finite() && gap >= 0.0);
            }
        }
    }
}

#[cfg(test)]
mod managed_tests {
    use super::*;
    #[test]
    fn managed_tab_edits_publish_after_the_native_borrow_and_silence_noops() {
        openapp_test_worker::on_main(|| {
            let mut model = crate::RichDocModel::new();
            let block = model.push_paragraph("a\tb", crate::RichStyle::plain());
            let selection = crate::DocSelection {
                caret: crate::DocAddress::Document {
                    block,
                    pos: crate::BytePos(0),
                    affinity: crate::Affinity::Downstream,
                },
                anchor: None,
            };
            let shared = crate::SharedRichDocModel::new(model);
            let revision = shared.revision_signal();
            let before = revision.get();
            let tabs = ParagraphTabs::new(
                [TabStop {
                    position: 100.0,
                    alignment: TabAlignment::Leading,
                    leader: TabLeader::None,
                }],
                None,
            );
            {
                let mut edit = shared.borrow_mut();
                assert_eq!(
                    edit.set_paragraph_tabs(selection, Some(tabs.clone())),
                    Ok(true)
                );
                assert_eq!(revision.get(), before);
            }
            let after = revision.get();
            assert!(after > before);
            assert_eq!(after, shared.revision());
            assert_eq!(
                shared
                    .borrow_mut()
                    .set_paragraph_tabs(selection, Some(tabs)),
                Ok(false)
            );
            assert_eq!(revision.get(), after);
        });
    }
}
