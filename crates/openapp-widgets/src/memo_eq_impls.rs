//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as an `openapp_signals::derived` output.
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). [`reflexive_eq!`](openapp_geo::reflexive_eq)
//! declares an [`Eq`] type (it will not accept a float-bearing one);
//! [`memo_eq_fields!`](openapp_geo::memo_eq_fields) compares a float-bearing
//! struct **field-wise**, pinning the field list against drift.
//!
//! The candidate set is exactly this crate's `pub` types that are
//! `Clone + PartialEq` — `derived`'s bound is `T: Clone + MemoEq`, so a
//! non-`Clone` type can never be a `derived` output.
//!
//! # Deliberately absent
//!
//! `DockNode` / `DockLayout` carry a live `Signal<usize>` (the tabbed slot's
//! active index), and `LayoutSnapshot` is an opaque serialization blob over a
//! private node tree. Neither is a *value* in the sense a memo can compare, and
//! neither is a plausible `derived` output; both reach `derived` through
//! `derived_with_eq` if an app ever needs it.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::{memo_eq_fields, reflexive_eq, MemoEq};

impl<E: MemoEq> MemoEq for crate::PageError<E> {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Load(a), Self::Load(b)) => a.memo_eq(b),
            (Self::Admission(a), Self::Admission(b)) => a == b,
            _ => false,
        }
    }
}
use crate::avatar::{AvatarShape, AvatarStatus};
use crate::badge::{BadgePosition, Severity};
use crate::button::IconPosition;
use crate::chip::ChipVariant;
use crate::combobox::MatchScore;
use crate::disclosure_group::ChevronPosition;
use crate::image::{ImageFit, ImageLoadState, ImageMetadata};
use crate::rich_doc_area::CaretFormat;

// w5-14c: `ScrollbarMode` moved to openapp-widget (its MemoEq with it).
// `ControlSize` is openapp-style's (its MemoEq with it).

use crate::sidebar::SidebarPosition;
use crate::tab_panel::{TabPosition, TabTearToken};
use crate::text::{TextRun, TruncationMode};
use crate::toast::{ToastPosition, ToastShowError};
use crate::toolbar::CollapsePriority;
use crate::tree::model::TreeNodeId;
use crate::vertical_align::VerticalAlign;
use crate::{DockAxis, DockPanelId, LayoutSnapshotError};

// Heat 2 / U6-1: `CalendarDate`, `Time` and `DateTime` are the civil family's
// (`openapp_civil`), which declares their memo equality.
reflexive_eq!(
    AvatarStatus,
    BadgePosition,
    ChevronPosition,
    ChipVariant,
    CollapsePriority,
    DockAxis,
    DockPanelId,
    IconPosition,
    ImageFit,
    LayoutSnapshotError,
    Severity,
    SidebarPosition,
    TabPosition,
    TabTearToken,
    ToastPosition,
    ToastShowError,
    TreeNodeId,
    TruncationMode,
    VerticalAlign,
);

memo_eq_fields!(MatchScore {
    score,
    matched_indices
});
memo_eq_fields!(CaretFormat {
    bold,
    italic,
    underline,
    strikethrough,
    superscript,
    subscript,
    align,
    paragraph_font_size,
    run_font_size,
    color,
    highlight,
    link,
    font_family,
    list,
    line_spacing,
    number_style
});

/// Variant-wise; `Rounded`'s radius goes through [`f32::memo_eq`], and a
/// variant change always compares unequal (the safe direction).
impl MemoEq for AvatarShape {
    fn memo_eq(&self, other: &Self) -> bool {
        use AvatarShape::*;
        match (self, other) {
            (Circle, Circle) | (Squircle, Squircle) => true,
            (Rounded(a), Rounded(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

// `TextRun`'s fields are private to `crate::text`, so its field-wise impl
// lives there next to the definition; this pins that it EXISTS, so deleting it
// breaks the build here rather than silently dropping `TextRun` from the
// declared set.
const _: fn(&TextRun, &TextRun) -> bool = MemoEq::memo_eq;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_date_and_time_flow_through_the_marker() {
        use crate::CalendarDate;
        let d = CalendarDate {
            year: 2026,
            month: 7,
            day: 27,
        };
        assert!(d.memo_eq(&d));
        assert!(!d.memo_eq(&CalendarDate { day: 28, ..d }));
    }

    #[test]
    fn float_bearing_widget_value_types_are_reflexive_on_nan() {
        assert!(AvatarShape::Rounded(f32::NAN).memo_eq(&AvatarShape::Rounded(f32::NAN)));
        assert!(!AvatarShape::Rounded(f32::NAN).memo_eq(&AvatarShape::Circle));
    }
}

reflexive_eq!(ImageLoadState);
memo_eq_fields!(ImageMetadata {
    source_key,
    natural_size,
    state
});

// The typed refusals the document widgets, token field and number parser
// publish through their `error_signal`s.
use crate::{
    NumberInputError, NumberInputErrorKind, PropertyError, PropertyErrorKind, TokenFieldError,
};
reflexive_eq!(
    NumberInputError,
    NumberInputErrorKind,
    PropertyError,
    PropertyErrorKind,
    TokenFieldError
);
// The document widgets' typed selections and identities.
use crate::{
    FilterNodeId, GraphEdgeId, GraphNodeId, GraphObject, GraphPortId, KanbanCardId, KanbanColumnId,
    ScheduleEventId, TimelineClipId, TimelineMarkerId, TimelineObject, TimelineTrackId,
};
reflexive_eq!(
    FilterNodeId,
    GraphEdgeId,
    GraphNodeId,
    GraphObject,
    GraphPortId,
    KanbanCardId,
    KanbanColumnId,
    ScheduleEventId,
    TimelineClipId,
    TimelineMarkerId,
    TimelineObject,
    TimelineTrackId
);
// The scheduler's published values (its handle's signal accessors).
use crate::{ScheduleMode, ScheduleProjection, ScheduleWindow};
reflexive_eq!(ScheduleMode, ScheduleProjection, ScheduleWindow);
