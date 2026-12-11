//! The host platform as a VALUE.
//!
//! Every platform-dependent decision that is not FFI — how a shortcut is
//! rendered, which font family `system-ui` means, whether ⌘ or Ctrl moves
//! the caret by a word — takes a [`Platform`] argument instead of a `cfg`,
//! so BOTH arms are witnessed on every host and the `cfg` folds exactly
//! once, in [`Platform::current`]. Lives in `openapp-geo` because it is the
//! one crate `openapp-platform`, `openapp-text` and `openapp-widgets` all
//! depend on.

/// The operating-system family the app runs on. Explicit platform values drive
/// portable accelerator matching and native presentation choices without requiring
/// those pure decisions to consult the operating system again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    /// macOS: ⌘ is the accelerator, glyph shortcuts, SF Pro / Menlo.
    MacOs,
    /// Windows: Ctrl is the accelerator, `Ctrl+Shift+Z` shortcuts,
    /// Segoe UI / Consolas.
    Windows,
    /// Linux and every other host: Ctrl is the accelerator; Linux resolves
    /// system-ui and monospace-ui through installed Noto/DejaVu alternatives.
    Linux,
}

impl Platform {
    /// The platform this binary was compiled for — the single `cfg` fold.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }

    /// Whether the virtual accelerator (`Modifiers::ACCELERATOR`) is the
    /// Command key (macOS) rather than Control (everywhere else).
    pub const fn accelerator_is_command(self) -> bool {
        matches!(self, Platform::MacOs)
    }
}
