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
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::{memo_eq_fields, reflexive_eq, MemoEq};

use crate::commands::ActionId;
use crate::filesystem::{FsEntry, FsEvent};
use crate::font_rendering::{FontHinting, FontRenderingPolicy};
use crate::menu::MenuRole;
use crate::mime::MimeType;
use crate::notification::{NotificationId, NotificationSound, PermissionState};
use crate::power::PowerState;
use crate::print::PrintOutcome;
use crate::spellcheck::WordVerdict;
use crate::tray::{ServiceBackendKind, TrayButton, TrayClick, TrayClickKind};

reflexive_eq!(
    ActionId,
    WordVerdict,
    FsEntry,
    FsEvent,
    MenuRole,
    NotificationId,
    NotificationSound,
    PermissionState,
    PowerState,
    PrintOutcome,
    ServiceBackendKind,
    TrayButton,
);

// Value types the umbrella does not export: their impls stay off the
// documented surface (rustdoc hides a `#[doc(hidden)]` impl), so no public
// API line names a type an app cannot name.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for FontHinting {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for FontRenderingPolicy {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for MimeType {}

memo_eq_fields!(TrayClick { button, kind });

/// Variant-wise; the `Scroll` delta goes through [`f64::memo_eq`].
impl MemoEq for TrayClickKind {
    fn memo_eq(&self, other: &Self) -> bool {
        use TrayClickKind::*;
        match (self, other) {
            (Single, Single) | (Double, Double) => true,
            (Scroll { delta: a }, Scroll { delta: b }) => a.memo_eq(b),
            _ => false,
        }
    }
}
