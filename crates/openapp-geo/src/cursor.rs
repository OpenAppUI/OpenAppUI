//! Cursor-icon vocabulary.
//!
//! [`CursorIcon`] is a flat enum naming the standard cross-platform cursor
//! icons. It lives in this zero-dependency leaf so both higher layers can name
//! one canonical type without a dependency cycle between them: `openapp-style`
//! uses it for the declarative `StyleProps.cursor` property, and `openapp-platform`
//! uses it as the value pushed to the OS. Platform translation (`CursorIcon` →
//! `winit::window::CursorIcon` / NSCursor / HCURSOR) lives in the platform
//! backends; this module ships only the vocabulary.

/// Cursor-icon identifier. The [`Default`] cursor is the platform pointer
/// (arrow on most desktops). `IBeam` is the text cursor; `Pointer` is the
/// click-to-activate "hand" cursor; the resize family covers axis-aligned
/// and diagonal resize affordances.
///
/// `#[non_exhaustive]` so v0.x can grow (e.g., add `Cell`, `VerticalText`,
/// `Alias`) without breaking an app. The enum is matched only here: the
/// platform backends translate it through the per-variant
/// `__private::CursorIconTable`, so a new icon is a compile error in each
/// backend's table rather than a silent wildcard default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[derive(Default)]
pub enum CursorIcon {
    /// Platform default (typically an arrow).
    #[default]
    Default,
    /// Click-to-activate "hand" pointer (links, buttons).
    Pointer,
    /// Text-edit caret ("I-beam").
    IBeam,
    /// Crosshair (precise pointing).
    Crosshair,
    /// East-edge resize.
    EResize,
    /// North-edge resize.
    NResize,
    /// North-east-corner resize.
    NeResize,
    /// North-west-corner resize.
    NwResize,
    /// South-edge resize.
    SResize,
    /// South-east-corner resize.
    SeResize,
    /// South-west-corner resize.
    SwResize,
    /// West-edge resize.
    WResize,
    /// East-west axis resize (horizontal).
    EwResize,
    /// North-south axis resize (vertical).
    NsResize,
    /// Diagonal resize (NE / SW).
    NeswResize,
    /// Diagonal resize (NW / SE).
    NwseResize,
    /// Generic "move" cursor.
    Move,
    /// Native copy drag cursor (arrow with copy badge).
    Copy,
    /// Active drag in progress (closed-fist / grabbing-hand).
    Grabbing,
    /// "Not allowed" / forbidden cursor.
    NotAllowed,
    /// Help cursor (question mark with arrow).
    Help,
    /// Long-running modal wait cursor (hourglass / spinner).
    Wait,
    /// Arrow + spinner for foreground-loading-but-still-interactive.
    Progress,
}
