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

use openapp_geo::{memo_eq_fields, reflexive_eq};

use crate::accessibility::AccessibilityPreferencesSnapshot;
use crate::app::AxPressRefused;
use crate::backend::{DeviceHandle, ResolvedBackend};
use crate::dialog::FileFilter;
use crate::error::{ContextMenuPolicy, MenuPolicy};
use crate::event::{EventResult, Key, Modifiers, MouseButton, ScrollPhase};
use crate::find_bar::{FindBarCommand, FindOptions, FindScope};
use crate::hotkey_service::{Hotkey, HotkeyError};
use crate::ime::{ImeState, ImeTransition};
use crate::shortcut::{ModifierMatch, Shortcut};
use crate::window::{WindowId, WindowKind};
use crate::{Backend, QuitDecision, QuitReason};

// NOT declared: `DialogKind` and `CapturedDialogConfig` (`src/dialog.rs`) and
// `ImeTraceEvent` (`src/ime_trace.rs`). All three are `pub`, `Clone` and
// `PartialEq`, and all three exist only behind
// `#[cfg(any(test, feature = "__test-mock-os"))]` / `feature = "__test-support"`:
// they are what a mock-OS harness records and asserts on, never on the ship
// path and never reactive values. This is the test-cfg class rule stated in
// `openapp_geo::memo_eq` ("Where a crate declares its types, and what is out
// of scope"), the same rule under which `openapp-paint` excludes
// `test_support::GoldenMode` and `openapp-signals` excludes
// `leak_check::LeakSnapshot`; `derived_with_eq` is the hatch for the
// hypothetical consumer.
reflexive_eq!(
    Backend,
    ContextMenuPolicy,
    DeviceHandle,
    EventResult,
    FileFilter,
    FindScope,
    FindOptions,
    ImeState,
    Key,
    ModifierMatch,
    Modifiers,
    MouseButton,
    ResolvedBackend,
    QuitDecision,
    QuitReason,
    ScrollPhase,
    Shortcut,
    WindowId,
    WindowKind,
);

// Value types the umbrella does not export in the default world (the
// headless-harness press refusal is test-support vocabulary, the hotkey error
// is DevTools vocabulary, the menu-bar policy is set through
// `WidgetApp::menu_bar_presentation`, the rest are framework-internal): their impls stay
// off the documented surface (rustdoc hides a `#[doc(hidden)]` impl), so no
// public API line names a type an app cannot name.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for FindBarCommand {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for Hotkey {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for ImeTransition {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for AxPressRefused {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for HotkeyError {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for MenuPolicy {}

memo_eq_fields!(AccessibilityPreferencesSnapshot {
    increase_contrast,
    reduce_motion,
    reduce_transparency,
    text_scale,
    chosen_system_colors
});
