//! Command selection and shortcut help share the registry/menu presentation.
//! The projection is read-only, visibility-gated and owned by the palette and
//! its construction scope. Activation rechecks current identities and gates.
//!
//! Mount a palette anywhere in the window's tree: it opens in the window's
//! popup layer, above every other widget, whatever its place among its
//! siblings.
//!
//! # Rows
//!
//! The rows are every command of the window: its menu rows, the actions it
//! owns, and the application's actions. That includes the action an
//! accelerator-class [`Button::shortcut`](crate::Button::shortcut) registers
//! for its button, titled with the button's label. Only the toggles
//! [`shortcut_palette`](crate::command_palette::shortcut_palette) registers
//! are left out: they are the framework's own.
//!
//! # Which window
//!
//! [`action_palette`], [`action_palette_items_keyed`] and [`shortcut_help`]
//! name no window. They read it once, when they are called: the window whose
//! body is building, else the focused window, else the main window. The
//! palette keeps that window for its whole life, whichever window has the
//! focus later. Call them while the window that mounts the palette builds, or
//! name the window with the `_in` forms.
use crate::command_palette::SHORTCUT_PALETTE_ACTION_PREFIX;
use crate::{command_palette::rank::score_with_keywords, CommandPalette};
use openapp_platform::WindowId;
use openapp_platform_services::command_entries_in;
pub use openapp_platform_services::CommandEntry;
use openapp_signals::{guarded_effect, EffectHandle, ReadSignal, Signal, SignalBinding};

/// The live command rows of [`action_palette_items_keyed`] /
/// [`action_palette_items_keyed_in`]: one value that owns both the rows signal
/// and the effect refreshing it. Read it like the signal (it derefs to
/// [`ReadSignal`]); the rows keep updating for as long as this value lives,
/// and dropping it ends the projection. A `ReadSignal` cloned out of it reads
/// the last rows once it is dropped.
#[must_use = "the rows stop updating when this value is dropped"]
pub struct ActionPaletteItems {
    items: ReadSignal<Vec<CommandEntry>>,
    _projection: EffectHandle,
}
impl std::ops::Deref for ActionPaletteItems {
    type Target = ReadSignal<Vec<CommandEntry>>;
    fn deref(&self) -> &Self::Target {
        &self.items
    }
}

/// Registry/menu projection for the current receiving window, refreshed while
/// `visible` is true, for as long as the returned value lives. The window is
/// read once, at this call (see [the module docs](self#which-window)).
pub fn action_palette_items_keyed(visible: impl Into<SignalBinding<bool>>) -> ActionPaletteItems {
    action_palette_items_keyed_in(
        visible,
        openapp_platform_services::commands::current_action_window(),
    )
}
/// Enabled, directly invocable commands for one receiving window: the
/// [`command_entries_in`] rows whose [`CommandEntry::can_invoke`] holds,
/// refreshed while `visible` is true, for as long as the returned value lives.
pub fn action_palette_items_keyed_in(
    visible: impl Into<SignalBinding<bool>>,
    window: WindowId,
) -> ActionPaletteItems {
    let (items, projection) = project(visible.into(), window, false);
    ActionPaletteItems {
        items,
        _projection: projection,
    }
}
fn project(
    visible: SignalBinding<bool>,
    window: WindowId,
    include_unavailable: bool,
) -> (ReadSignal<Vec<CommandEntry>>, EffectHandle) {
    let items = Signal::new(Vec::new());
    let output = items.clone();
    let lifetime = guarded_effect(move || {
        if visible.get() {
            let rows = command_entries_in(window)
                .into_iter()
                .filter(|entry| {
                    include_unavailable
                        || (entry.can_invoke()
                            && !entry
                                .identity
                                .to_string()
                                .starts_with(SHORTCUT_PALETTE_ACTION_PREFIX))
                })
                .collect();
            output.set_if_changed(rows);
        }
    });
    (items.read_only(), lifetime)
}
/// Build a command palette in the current receiving window. The same as
/// [`action_palette_in`] for the window whose action context is current when
/// this is called: the window whose body is building, else the focused window,
/// else the main window. The window is read once, at this call, and the
/// palette keeps it.
pub fn action_palette(visible: impl Into<SignalBinding<bool>>) -> CommandPalette<CommandEntry> {
    action_palette_in(
        visible,
        openapp_platform_services::commands::current_action_window(),
    )
}
/// Build an actionable palette with the same explicit window for lookup and activation.
/// Rows come from [`action_palette_items_keyed_in`]; choosing one calls
/// [`CommandEntry::invoke`], which rechecks the command's identity and gates.
pub fn action_palette_in(
    visible: impl Into<SignalBinding<bool>>,
    window: WindowId,
) -> CommandPalette<CommandEntry> {
    palette(visible.into(), window, false)
}
/// Searchable command and shortcut help in the current receiving window. The
/// same as [`shortcut_help_in`] for the window whose action context is current
/// when this is called: the window whose body is building, else the focused
/// window, else the main window. The window is read once, at this call, and
/// the help keeps it.
pub fn shortcut_help(visible: impl Into<SignalBinding<bool>>) -> CommandPalette<CommandEntry> {
    shortcut_help_in(
        visible,
        openapp_platform_services::commands::current_action_window(),
    )
}
/// Searchable command and shortcut help for an explicit window, using the
/// existing palette lifecycle. Disabled commands stay visible. A shadowed
/// shortcut does not disable direct invocation. Built-in editor roles are
/// informational; runtime focus owns them.
pub fn shortcut_help_in(
    visible: impl Into<SignalBinding<bool>>,
    window: WindowId,
) -> CommandPalette<CommandEntry> {
    palette(visible.into(), window, true)
}
fn palette(
    visible: SignalBinding<bool>,
    window: WindowId,
    include_unavailable: bool,
) -> CommandPalette<CommandEntry> {
    let (items, lifetime) = project(visible.clone(), window, include_unavailable);
    let palette = CommandPalette::new(visible)
        .with_owned_projection_effect(lifetime)
        .items(items)
        .row_enabled(CommandEntry::can_invoke)
        .matcher(|entry: &CommandEntry, query| {
            let identity = entry.identity.to_string();
            let mut keywords: Vec<_> = entry.keywords.iter().map(String::as_str).collect();
            keywords.push(identity.as_str());
            score_with_keywords(query, &entry.title, &keywords)
        });
    palette.activated().listen(|entry| {
        entry.invoke();
    });
    palette
}
