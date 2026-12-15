//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as an [`openapp_signals::derived`] output.
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). Every public value type therefore declares which
//! of the two routes it takes:
//!
//! * [`reflexive_eq!`](openapp_geo::reflexive_eq) — the type is [`Eq`], so `==`
//!   is already total. The macro will not accept a float-bearing type:
//!   `ReflexiveEq`'s supertrait is `Eq`.
//! * [`memo_eq_fields!`](openapp_geo::memo_eq_fields) — the type carries an
//!   `f32`/`f64` (directly or through a member), so the compare goes
//!   **field-wise**, with an exhaustive destructuring that makes a later field
//!   addition a compile error rather than a silently dropped comparison.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::{memo_eq_fields, reflexive_eq, MemoEq};

use crate::accessibility_publish::AxRelations;
use crate::animation::{Easing, SpringConfig};
use crate::build_arena::Child;
use crate::find_bar_overlay::FindBarRegion;
use crate::findable::{FindMatch, FindParticipation};
use crate::findable_registry::FindableId;
use crate::focus::FocusScopeId;
use crate::interception::InterceptorHandle;
use crate::items::ItemInks;
use crate::layout::{
    GridChildPlacement, GridTrackContribution, LayoutStyle, OwnSize, SelfAlign,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution,
};
use crate::paint::PaintTarget;
use crate::popup::{OutsideClickDelivery, PopupAnchor, PopupDismissReason, PopupId};
use crate::reactive::{Loadable, SuspenseState};
use crate::runtime::{DialogDismissReason, DialogId};
use crate::scrollbar::{ScrollbarAxis, ScrollbarKind, ScrollbarMode};
use crate::text_registry::TextModelToken;
use crate::widget::{ChildClip, StickyEdge};
use crate::window_size::SizeClass;

reflexive_eq!(
    crate::TaskPhase,
    crate::Affinity,
    crate::ItemState,
    crate::CaretPlacement,
    crate::DeadlineRequest,
    crate::Appearance,
    Child,
    FindBarRegion,
    crate::PseudoStateRead,
    FindMatch,
    FindParticipation,
    InterceptorHandle,
    OutsideClickDelivery,
    PaintTarget,
    PopupDismissReason,
    ScrollbarAxis,
    ScrollbarKind,
    ScrollbarMode,
    SelfAlign,
    SizeClass,
    StickyEdge,
    TextModelToken,
);

impl<T: MemoEq, E: MemoEq> MemoEq for crate::TaskState<T, E> {
    fn memo_eq(&self, other: &Self) -> bool {
        use crate::TaskState::*;
        match (self, other) {
            (Succeeded(a), Succeeded(b)) => a.memo_eq(b),
            (Failed(a), Failed(b)) => a.memo_eq(b),
            (Idle, Idle)
            | (Running, Running)
            | (Interrupted, Interrupted)
            | (Cancelled, Cancelled)
            | (Retired, Retired) => true,
            _ => false,
        }
    }
}

memo_eq_fields!(ChildClip {
    band,
    corner_radius
});
memo_eq_fields!(ItemInks {
    selected,
    pointer,
    disabled_opacity
});
memo_eq_fields!(SpringConfig {
    stiffness,
    damping,
    initial_velocity
});
memo_eq_fields!(GridChildPlacement {
    id,
    column,
    row,
    col_span,
    row_span
});
memo_eq_fields!(StructuralChildPlacement { id, rect, hidden });
memo_eq_fields!(StructuralPlacement { own_size, children });
memo_eq_fields!(LayoutStyle {
    margin,
    width,
    height,
    min_width,
    min_height,
    max_width,
    max_height,
    aspect_ratio,
    aspect_ratio_insets,
    flex_grow,
    flex_shrink,
    align_self
});

/// Variant-wise; a variant change always compares unequal (safe direction).
impl MemoEq for Easing {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Easing::Linear, Easing::Linear)
            | (Easing::EaseIn, Easing::EaseIn)
            | (Easing::EaseOut, Easing::EaseOut)
            | (Easing::EaseInOut, Easing::EaseInOut) => true,
            (Easing::Spring(a), Easing::Spring(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

/// Variant-wise. Every variant carries a [`Point`](openapp_geo::Point), which
/// is reflexive on `NaN` through its own field-wise impl.
impl MemoEq for PopupAnchor {
    fn memo_eq(&self, other: &Self) -> bool {
        use PopupAnchor::*;
        match (self, other) {
            (Below { offset: a }, Below { offset: b })
            | (Above { offset: a }, Above { offset: b })
            | (Left { offset: a }, Left { offset: b })
            | (Right { offset: a }, Right { offset: b })
            | (WindowCenter { offset: a }, WindowCenter { offset: b })
            | (AtPoint(a), AtPoint(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

/// Variant-wise. The recursive `MinMax` arm derefs the boxes by hand:
/// `Box<T>` only forwards `MemoEq` for a `ReflexiveEq` `T` (it is
/// `#[fundamental]`, so a general forwarding impl would be a coherence
/// conflict), and this type is float-bearing.
impl MemoEq for GridTrackContribution {
    fn memo_eq(&self, other: &Self) -> bool {
        use GridTrackContribution::*;
        match (self, other) {
            (Px(a), Px(b)) | (Fr(a), Fr(b)) => a.memo_eq(b),
            (Auto, Auto) => true,
            (MinMax(a1, a2), MinMax(b1, b2)) => (**a1).memo_eq(&**b1) && (**a2).memo_eq(&**b2),
            _ => false,
        }
    }
}

/// Variant-wise; the fixed size field-wise.
impl MemoEq for OwnSize {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (OwnSize::Fixed(a), OwnSize::Fixed(b)) => a.memo_eq(b),
            (OwnSize::Auto, OwnSize::Auto) | (OwnSize::Measured, OwnSize::Measured) => true,
            _ => false,
        }
    }
}

/// Variant-wise, field-wise inside each variant.
impl MemoEq for TaffyStyleContribution {
    fn memo_eq(&self, other: &Self) -> bool {
        use TaffyStyleContribution::*;
        match (self, other) {
            (
                FlexContainer {
                    axis: a1,
                    gap: a2,
                    padding: a3,
                    align: a4,
                    justify: a5,
                },
                FlexContainer {
                    axis: b1,
                    gap: b2,
                    padding: b3,
                    align: b4,
                    justify: b5,
                },
            ) => {
                a1.memo_eq(b1)
                    && a2.memo_eq(b2)
                    && a3.memo_eq(b3)
                    && a4.memo_eq(b4)
                    && a5.memo_eq(b5)
            }
            (
                FillContainer {
                    border: a0,
                    padding: a1,
                    padding_start: a2,
                    padding_end: a3,
                    full_bleed_child: a4,
                    align: a5,
                    pass_through: a6,
                },
                FillContainer {
                    border: b0,
                    padding: b1,
                    padding_start: b2,
                    padding_end: b3,
                    full_bleed_child: b4,
                    align: b5,
                    pass_through: b6,
                },
            ) => {
                a0.memo_eq(b0)
                    && a1.memo_eq(b1)
                    && a2.memo_eq(b2)
                    && a3.memo_eq(b3)
                    && a4.memo_eq(b4)
                    && a5.memo_eq(b5)
                    && a6.memo_eq(b6)
            }
            (GrowSpacer, GrowSpacer) | (IntrinsicFill, IntrinsicFill) => true,
            (FixedSpacer { size: a }, FixedSpacer { size: b }) => a.memo_eq(b),
            (
                GridContainer {
                    columns: a1,
                    rows: a2,
                    column_gap: a3,
                    row_gap: a4,
                    placements: a5,
                    align_items: a6,
                },
                GridContainer {
                    columns: b1,
                    rows: b2,
                    column_gap: b3,
                    row_gap: b4,
                    placements: b5,
                    align_items: b6,
                },
            ) => {
                a1.memo_eq(b1)
                    && a2.memo_eq(b2)
                    && a3.memo_eq(b3)
                    && a4.memo_eq(b4)
                    && a5.memo_eq(b5)
                    && a6.memo_eq(b6)
            }
            (
                StructuralContainer {
                    own_size: a1,
                    children: a2,
                },
                StructuralContainer {
                    own_size: b1,
                    children: b2,
                },
            ) => a1.memo_eq(b1) && a2.memo_eq(b2),
            (
                ScrollViewport {
                    content_id: a1,
                    horizontal: a2,
                },
                ScrollViewport {
                    content_id: b1,
                    horizontal: b2,
                },
            ) => a1.memo_eq(b1) && a2.memo_eq(b2),
            _ => false,
        }
    }
}

impl<T: MemoEq> MemoEq for SuspenseState<T> {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (SuspenseState::Loading, SuspenseState::Loading) => true,
            (SuspenseState::Ready(a), SuspenseState::Ready(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

impl<T: MemoEq, E: MemoEq> MemoEq for Loadable<T, E> {
    fn memo_eq(&self, other: &Self) -> bool {
        use Loadable::*;
        match (self, other) {
            (Idle, Idle) | (Loading, Loading) => true,
            (Reloading(a), Reloading(b)) | (Ready(a), Ready(b)) => a.memo_eq(b),
            (Failed(a), Failed(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

// `AxRelations` is publish-path plumbing the umbrella does not export: its impl
// stays off the documented surface so no public API line names a type no app
// can name.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for AxRelations {}

// The runtime's overlay, focus-scope and findable identities: the umbrella
// does not export them (no public API produces or consumes one), so their
// impls stay off the documented surface too.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for DialogDismissReason {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for DialogId {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for FindableId {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for FocusScopeId {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for PopupId {}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::space::{Point, Rect};
    use openapp_geo::Size;

    #[test]
    fn float_bearing_widget_types_are_reflexive_on_nan() {
        let c = ChildClip {
            band: Rect {
                origin: Point::new(f32::NAN, 0.0),
                size: Size {
                    width: 1.0,
                    height: 1.0,
                },
            },
            corner_radius: f32::NAN,
        };
        assert!(c.memo_eq(&c));
        assert!(!c.memo_eq(&ChildClip {
            corner_radius: 4.0,
            ..c
        }));

        let s = SpringConfig {
            stiffness: f32::NAN,
            damping: 1.0,
            initial_velocity: 0.0,
        };
        assert!(Easing::Spring(s).memo_eq(&Easing::Spring(s)));
        // A changed sibling field next to the NaN is still seen.
        assert!(!Easing::Spring(s).memo_eq(&Easing::Spring(SpringConfig { damping: 2.0, ..s })));
    }

    #[test]
    fn recursive_grid_track_is_reflexive_on_nan() {
        let t = GridTrackContribution::MinMax(
            Box::new(GridTrackContribution::Px(f32::NAN)),
            Box::new(GridTrackContribution::Fr(1.0)),
        );
        assert!(t.memo_eq(&t));
        assert!(!t.memo_eq(&GridTrackContribution::MinMax(
            Box::new(GridTrackContribution::Px(f32::NAN)),
            Box::new(GridTrackContribution::Fr(2.0)),
        )));
    }
}
