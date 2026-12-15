//! [`Findable`] trait + [`FindOptions`] + [`FindMatch`] +
//! [`ReplaceAllTransaction`] — RE-EXPORT shim.
//!
//! # The seam lives in `openapp-widget`
//!
//! The definitions live in `openapp_widget::findable`, so the
//! [`openapp_widget::Widget`] trait can name `Findable` directly (no erased
//! registry, no per-widget downcast bridge) and expose the object-safe
//! [`openapp_widget::Widget::as_findable`] hook; `openapp-widget` cannot
//! name `openapp_text::Findable` without closing the
//! `openapp-text → openapp-widget` dependency cycle. This module simply
//! RE-EXPORTS them so every existing `openapp_text::Findable` (and
//! umbrella `openapp::Findable`) import path keeps compiling verbatim —
//! the type identity is unchanged (they are the SAME types, re-exported).
//!
//! The canonical definitions + the unit tests now live in
//! `crates/openapp-widget/src/findable.rs`; the cross-crate contract
//! witness lives in `crates/openapp-text/tests/misc_3/findable_v2_contract.rs`.

pub use openapp_widget::{
    FindMatch, FindOptions, FindParticipation, FindScope, Findable, ReplaceAllTransaction,
};
