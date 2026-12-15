//! One prepared paragraph spacing policy for body, cells and page regions.
use crate::ParagraphSpacing;
use openapp_geo::MemoEq;

/// How a paragraph enters its destination's flow.
/// Soft continuations suppress adjacent paragraph spacing; explicit breaks preserve authored
/// leading space through the shared transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParagraphBoundary {
    /// Beginning of an original story.
    Start,
    /// The preceding original block remains in the same physical flow.
    SameFlow,
    /// Automatic page/column continuation: discard before/after spacing.
    Soft,
    /// Authored page/column break: preserve this paragraph's own before.
    Hard,
}

/// Actual destination capacity and the original native first visual line.
/// The shared transition checks this measured line against the fresh destination after page-region
/// reserves, rather than estimating from font size.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct FirstLineSlot {
    /// Available inner height in a fresh destination, after region reserves.
    pub capacity: f32,
    /// Actual original native line-box height, including shaped empty text.
    pub line_height: f32,
}

impl FirstLineSlot {
    /// A slot with `capacity` inner height for a first line `line_height` tall.
    pub fn new(capacity: f32, line_height: f32) -> Self {
        Self {
            capacity,
            line_height,
        }
    }
}

/// Spacing derived once by the common original-story preparation owner.
/// Layout and pagination consume the same prepared spacing and keep policies for original body,
/// cell and region paragraphs.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PreparedParagraphTransition {
    authored: ParagraphSpacing,
    ordinary_before: f32,
    adjacent_before: Option<f32>,
    pagination: crate::ParagraphPagination,
}
impl PreparedParagraphTransition {
    fn prepare(authored: ParagraphSpacing, previous_after: Option<f32>, gap: f32) -> Self {
        let authored = authored.normalized();
        let adjacent_before = previous_after.map(|after| after.max(authored.before));
        Self {
            authored,
            ordinary_before: authored.before,
            adjacent_before,
            pagination: Default::default(),
        }
        .with_block_gap(gap)
    }

    /// Pagination can consume a newly configured index gap before the next
    /// continuous restack. Keep the prepared authored adjacency and resolve
    /// its current gap here, without subtraction, reshaping or a style fold.
    pub(crate) fn with_block_gap(mut self, gap: f32) -> Self {
        self.ordinary_before = self
            .adjacent_before
            .map_or(self.authored.before, |before| finite_add(before, gap));
        self
    }

    /// Resolved native-line pagination constraints.
    pub fn pagination(self) -> crate::ParagraphPagination {
        self.pagination
    }

    pub(super) fn with_pagination(mut self, policy: crate::ParagraphPagination) -> Self {
        self.pagination = policy.normalized();
        self
    }

    /// Resolve the prepared lead without changing the authored value.
    /// A fresh hard/start boundary leaves room for its actual first line.
    pub fn leading(self, boundary: ParagraphBoundary, fresh: Option<FirstLineSlot>) -> f32 {
        match boundary {
            ParagraphBoundary::Soft => 0.0,
            ParagraphBoundary::SameFlow => self.ordinary_before,
            ParagraphBoundary::Start | ParagraphBoundary::Hard => {
                fresh.map_or(self.authored.before, |slot| {
                    if !slot.capacity.is_finite() || !slot.line_height.is_finite() {
                        return slot.capacity - slot.line_height;
                    }
                    self.authored
                        .before
                        .min((slot.capacity - slot.line_height).max(0.0))
                })
            }
        }
    }

    // Cache reuse keeps the already resolved authored value; only the common
    // stack recomputes its neighbor-dependent lead. No second style fold.
    pub(super) fn original_spacing(self) -> ParagraphSpacing {
        self.authored
    }

    /// Full original terminal extent, before physical cut suppression.
    pub fn terminal_after(self) -> f32 {
        self.authored.after
    }

    /// Physical after for a terminal story or an authored closing boundary.
    /// `outgoing` describes the cut AFTER this source phase, not the boundary
    /// that originally introduced the fragment. A finished continuation can
    /// retain after inside its current band even if it entered on a soft cut.
    ///
    /// Ordinary adjacent paragraphs transfer after to the next prepared lead;
    /// they must not charge this terminal resolver as well. Resolve once and
    /// complete the After source phase even when the result is zero or capped.
    /// Never advance a destination just to pay the suppressed remainder.
    pub fn physical_trailing(self, outgoing: ParagraphBoundary, remaining: f32) -> f32 {
        // Preserve raw invalid native capacity for the existing typed validator.
        if !remaining.is_finite() {
            return remaining;
        }
        if outgoing == ParagraphBoundary::Soft {
            return 0.0;
        }
        self.authored.after.min(remaining.max(0.0))
    }
}
impl MemoEq for PreparedParagraphTransition {
    fn memo_eq(&self, other: &Self) -> bool {
        self.authored.memo_eq(&other.authored)
            && self.ordinary_before.memo_eq(&other.ordinary_before)
            && self.adjacent_before.memo_eq(&other.adjacent_before)
            && self.pagination.memo_eq(&other.pagination)
    }
}
impl MemoEq for FirstLineSlot {
    fn memo_eq(&self, other: &Self) -> bool {
        self.capacity.memo_eq(&other.capacity) && self.line_height.memo_eq(&other.line_height)
    }
}
impl MemoEq for ParagraphBoundary {
    fn memo_eq(&self, other: &Self) -> bool {
        self == other
    }
}

/// Preserve existing f32 rounding whenever representable. Saturate only a
/// finite-input overflow; native NaN/Inf remains visible to typed validation.
pub(crate) fn finite_add(a: f32, b: f32) -> f32 {
    let sum = a + b;
    if sum.is_finite() || !a.is_finite() || !b.is_finite() {
        sum
    } else {
        (f64::from(a) + f64::from(b)).clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32
    }
}

/// Existing stacks differ in addition order. Retain that rounding/default
/// pixel contract while deriving the gap policy in this one owner.
#[derive(Clone, Copy)]
pub(super) enum StackOrder {
    Body,
    Linear,
}
pub(super) struct ParagraphStack {
    previous: Option<(f32, f32, PreparedParagraphTransition)>,
    gap: f32,
    order: StackOrder,
}
impl ParagraphStack {
    pub(super) fn new(gap: f32, order: StackOrder) -> Self {
        Self {
            previous: None,
            gap,
            order,
        }
    }
    pub(super) fn push(
        &mut self,
        spacing: ParagraphSpacing,
        height: f32,
    ) -> (f32, PreparedParagraphTransition) {
        let transition = PreparedParagraphTransition::prepare(
            spacing,
            self.previous.map(|(_, _, t)| t.terminal_after()),
            self.gap,
        );
        let y = self.previous.map_or_else(
            || transition.leading(ParagraphBoundary::Start, None),
            |(y, h, _)| {
                let lead = transition.leading(ParagraphBoundary::SameFlow, None);
                match self.order {
                    StackOrder::Body => finite_add(y, finite_add(h, lead)),
                    StackOrder::Linear => finite_add(finite_add(y, h), lead),
                }
            },
        );
        self.previous = Some((y, height, transition));
        (y, transition)
    }
    pub(super) fn finish(&self) -> f32 {
        self.previous.map_or(0.0, |(y, h, t)| {
            finite_add(finite_add(y, h), t.terminal_after())
        })
    }
}
