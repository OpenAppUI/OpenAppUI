//! Workspace-only plumbing — **OUTSIDE semver**.
//!
//! The release ships ONE package; the sub-crates are internal and pinned with
//! `=`. This module is the seam a sibling crate reaches that an app never
//! sees: the umbrella does not re-export it (pinned by
//! `tests/misc_13/conf_foreign_crates_off_the_umbrella.rs`), it is
//! `#[doc(hidden)]`, and its shape changes whenever a variant is added.
//!
//! **Why it exists — growable enums are matched only at home (policy P1).**
//! [`CursorIcon`] is a `#[non_exhaustive]` input enum. `openapp-platform`
//! turns it into the windowing backend's cursor, a type this leaf crate must
//! not name. Instead of a wildcard arm there (which would hide the next
//! icon), the platform fills in `CursorIconTable` — one field per variant —
//! and this crate does the match. A new icon is a new field, so the platform's
//! table stops compiling until it names the backend cursor for it.
//!
//! The flex vocabulary ([`FlexDirection`], [`AlignItems`], [`JustifyContent`]; audit A27
//! stage b) is lowered the same way: `openapp-widget`'s connected solve and
//! `openapp-layout` turn it into `taffy`'s types, which this crate never names,
//! through one table per enum with one field per variant.

use crate::{AlignItems, CursorIcon, FlexDirection, JustifyContent};

/// One value per [`CursorIcon`] variant; [`Self::pick`] selects by icon.
#[derive(Clone, Copy, Debug)]
pub struct CursorIconTable<T> {
    /// For [`CursorIcon::Default`].
    pub default: T,
    /// For [`CursorIcon::Pointer`].
    pub pointer: T,
    /// For [`CursorIcon::IBeam`].
    pub i_beam: T,
    /// For [`CursorIcon::Crosshair`].
    pub crosshair: T,
    /// For [`CursorIcon::EResize`].
    pub e_resize: T,
    /// For [`CursorIcon::NResize`].
    pub n_resize: T,
    /// For [`CursorIcon::NeResize`].
    pub ne_resize: T,
    /// For [`CursorIcon::NwResize`].
    pub nw_resize: T,
    /// For [`CursorIcon::SResize`].
    pub s_resize: T,
    /// For [`CursorIcon::SeResize`].
    pub se_resize: T,
    /// For [`CursorIcon::SwResize`].
    pub sw_resize: T,
    /// For [`CursorIcon::WResize`].
    pub w_resize: T,
    /// For [`CursorIcon::EwResize`].
    pub ew_resize: T,
    /// For [`CursorIcon::NsResize`].
    pub ns_resize: T,
    /// For [`CursorIcon::NeswResize`].
    pub nesw_resize: T,
    /// For [`CursorIcon::NwseResize`].
    pub nwse_resize: T,
    /// For [`CursorIcon::Move`].
    pub r#move: T,
    /// For [`CursorIcon::Copy`].
    pub copy: T,
    /// For [`CursorIcon::Grabbing`].
    pub grabbing: T,
    /// For [`CursorIcon::NotAllowed`].
    pub not_allowed: T,
    /// For [`CursorIcon::Help`].
    pub help: T,
    /// For [`CursorIcon::Wait`].
    pub wait: T,
    /// For [`CursorIcon::Progress`].
    pub progress: T,
}

impl<T> CursorIconTable<T> {
    /// The entry for `icon`.
    pub fn pick(self, icon: CursorIcon) -> T {
        match icon {
            CursorIcon::Default => self.default,
            CursorIcon::Pointer => self.pointer,
            CursorIcon::IBeam => self.i_beam,
            CursorIcon::Crosshair => self.crosshair,
            CursorIcon::EResize => self.e_resize,
            CursorIcon::NResize => self.n_resize,
            CursorIcon::NeResize => self.ne_resize,
            CursorIcon::NwResize => self.nw_resize,
            CursorIcon::SResize => self.s_resize,
            CursorIcon::SeResize => self.se_resize,
            CursorIcon::SwResize => self.sw_resize,
            CursorIcon::WResize => self.w_resize,
            CursorIcon::EwResize => self.ew_resize,
            CursorIcon::NsResize => self.ns_resize,
            CursorIcon::NeswResize => self.nesw_resize,
            CursorIcon::NwseResize => self.nwse_resize,
            CursorIcon::Move => self.r#move,
            CursorIcon::Copy => self.copy,
            CursorIcon::Grabbing => self.grabbing,
            CursorIcon::NotAllowed => self.not_allowed,
            CursorIcon::Help => self.help,
            CursorIcon::Wait => self.wait,
            CursorIcon::Progress => self.progress,
        }
    }
}

/// One value per [`FlexDirection`] variant; [`Self::pick`] selects.
#[derive(Clone, Copy, Debug)]
pub struct FlexDirectionTable<T> {
    /// For [`FlexDirection::Row`].
    pub row: T,
    /// For [`FlexDirection::Column`].
    pub column: T,
}

impl<T> FlexDirectionTable<T> {
    /// The entry for `direction`.
    pub fn pick(self, direction: FlexDirection) -> T {
        match direction {
            FlexDirection::Row => self.row,
            FlexDirection::Column => self.column,
        }
    }
}

/// One value per [`AlignItems`] variant; [`Self::pick`] selects.
#[derive(Clone, Copy, Debug)]
pub struct AlignItemsTable<T> {
    /// For [`AlignItems::Start`].
    pub start: T,
    /// For [`AlignItems::Center`].
    pub center: T,
    /// For [`AlignItems::End`].
    pub end: T,
    /// For [`AlignItems::Stretch`].
    pub stretch: T,
}

impl<T> AlignItemsTable<T> {
    /// The entry for `align`.
    pub fn pick(self, align: AlignItems) -> T {
        match align {
            AlignItems::Start => self.start,
            AlignItems::Center => self.center,
            AlignItems::End => self.end,
            AlignItems::Stretch => self.stretch,
        }
    }
}

/// One value per [`JustifyContent`] variant; [`Self::pick`] selects.
#[derive(Clone, Copy, Debug)]
pub struct JustifyContentTable<T> {
    /// For [`JustifyContent::Start`].
    pub start: T,
    /// For [`JustifyContent::Center`].
    pub center: T,
    /// For [`JustifyContent::End`].
    pub end: T,
    /// For [`JustifyContent::SpaceBetween`].
    pub space_between: T,
    /// For [`JustifyContent::SpaceAround`].
    pub space_around: T,
    /// For [`JustifyContent::SpaceEvenly`].
    pub space_evenly: T,
}

impl<T> JustifyContentTable<T> {
    /// The entry for `justify`.
    pub fn pick(self, justify: JustifyContent) -> T {
        match justify {
            JustifyContent::Start => self.start,
            JustifyContent::Center => self.center,
            JustifyContent::End => self.end,
            JustifyContent::SpaceBetween => self.space_between,
            JustifyContent::SpaceAround => self.space_around,
            JustifyContent::SpaceEvenly => self.space_evenly,
        }
    }
}
