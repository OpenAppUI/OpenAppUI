//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as an `openapp_signals::derived` output.
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). Tightening that bound stranded every framework
//! value type that had not declared the tier (finding N2), and an application
//! **cannot** repair the gap: both the trait and the type are foreign to it, so
//! the orphan rule forbids the impl exactly as it does for
//! `openapp_paint::Color`.
//!
//! # Why a DevTools crate is in the tier at all
//!
//! Because its types ship. [`DevToolsWindowId`](crate::DevToolsWindowId),
//! [`DevToolsHotkey`](crate::DevToolsHotkey) and [`OpenError`](crate::OpenError)
//! are first-class **umbrella** exports under `openapp/devtools` — the feature
//! `examples/counter --features devtools` turns on — so `openapp::
//! DevToolsWindowId` is a type an app names, stores after `install_devtools`
//! returns, and puts in a `derived` (`derived(|| session.get().map(|s|
//! s.window_id))`). `devtools` is a shipping feature, not a `#[cfg(test)]`
//! gate, so the test-cfg exclusion class in [`openapp_geo::memo_eq`] does not
//! apply to any of them.
//!
//! # The routes
//!
//! Every type here is [`Eq`] (identity newtypes and C-like enums — no `f32` /
//! `f64` anywhere in the crate's public value surface), so all of them take
//! the one-line marker route,
//! [`reflexive_eq!`](openapp_geo::reflexive_eq). Nothing here needs
//! [`memo_eq_fields!`](openapp_geo::memo_eq_fields), which is the field-wise
//! route a float-bearing struct must take.
//!
//! # Feature gating
//!
//! This module is compiled under `devtools` — the same gate as `inner`, and
//! the gate that activates the optional `openapp-geo` dep the traits are named
//! through. Without it the crate is an empty rlib with no public items, so
//! there is nothing to declare. The four `widget-body` types are gated a
//! second time, matching their definitions.
//!
//! The candidate set is exactly this crate's `pub` types that are
//! `Clone + PartialEq`: `derived`'s bound is `T: Clone + MemoEq`, so a
//! non-`Clone` type can never be a `derived` output, and a non-`PartialEq` one
//! has no equality to lift. That leaves out the pane/overlay query objects and
//! Widgets (`SignalGraph`, `EventLog`, `FpsPane`, `DirtyDiffPaneWidget`, …),
//! which are behaviour, and the `Clone`-but-not-`PartialEq` row records
//! (`SignalGraphNode`, `PaintedBar`, `ReconstructedRow`, `DirtyDiffCell`, …),
//! which are readback structs a witness inspects field-wise.
//!
//! Adding a public value type to this crate? Add it here in the same change —
//! `openapp/tests/fix_n2p1_framework_types_flow_through_plain_derived.rs` is
//! the standing gate that this file exists at all.

use openapp_geo::reflexive_eq;

use crate::panes::SignalGraphEdge;
use crate::{DevToolsHotkey, DevToolsWindowId, OpenError};

reflexive_eq!(DevToolsHotkey, DevToolsWindowId, OpenError);

#[cfg(any(test, feature = "__test-support"))]
reflexive_eq!(crate::DevToolsInstallRefused);

// The pane value types below are DevTools internals the umbrella does not
// export: their impls stay off the documented surface so no public API line
// names a type no app can name.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for SignalGraphEdge {}

// The pane-Widget value types. `widget-body` is the feature that compiles the
// pane bodies (it activates the openapp-widget/-widgets/-style deps); the
// umbrella's `devtools` feature turns it on, so these are on the same ship
// path as the four above. `FlameMode` in particular is the mode a DevTools
// host drives from a `Signal` and reads back through a `derived`.
#[cfg(feature = "widget-body")]
use crate::{CellKind, DirtyDiffPivot, FlameMode, ReconstructEdge};

#[cfg(feature = "widget-body")]
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for CellKind {}
#[cfg(feature = "widget-body")]
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for DirtyDiffPivot {}
#[cfg(feature = "widget-body")]
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for FlameMode {}
#[cfg(feature = "widget-body")]
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for ReconstructEdge {}
