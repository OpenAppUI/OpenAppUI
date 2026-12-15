//! Shared command collection for accelerator dispatch, inspection and palettes.
use crate::{commands, menu, ActionId, MenuItem, MenuRole};
use openapp_platform::{Key, ModifierMatch, Modifiers, Shortcut, WindowId};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    rc::Rc,
};

/// Identity shared by menu aliases, command projections and accelerator diagnostics.
/// Rows of [`command_entries_in`] are deduplicated by it, and
/// [`CommandEntry::invoke`] re-resolves it in the receiving window.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CommandIdentity {
    /// A registry command, including menu rows that reference it.
    Action(ActionId),
    /// An independent menu event identified by its application-authored ID.
    MenuAction(ActionId),
    /// A built-in menu role; edit roles remain owned by the focused editor.
    MenuRole(MenuRole),
}
impl fmt::Display for CommandIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Action(id) | Self::MenuAction(id) => write!(f, "{id}"),
            Self::MenuRole(role) => write!(f, "{role:?}"),
        }
    }
}
/// Registration source, in dispatch precedence order.
/// Each [`ShortcutCandidate`] names where its accelerator was registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutSource {
    /// An installed menu row.
    Menu,
    /// A registered action.
    Action,
}
/// Why a matching candidate does or does not receive the accelerator.
/// Reported per [`ShortcutCandidate`] by [`resolve_shortcut`] without running anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutDisposition {
    /// First eligible candidate in the shared precedence order.
    Selected,
    /// Explicit enabled gate is false.
    Disabled,
    /// A prior candidate or local definition of the same action wins.
    Shadowed,
    /// Registration belongs to a different window.
    OtherWindow,
    /// Acceptance belongs to the focused editor, outside the accelerator tier.
    FocusedEditor,
    /// The chord is outside the accelerator tier
    /// ([`Shortcut::accelerator_tier`]): it has no accelerator-class modifier
    /// and is not a function-row key, so a key press goes to the focused
    /// widget and never runs this candidate, whatever its gates. The command
    /// can still be invoked directly (a menu row, a palette).
    NotAccelerator,
}
/// Read-only diagnostics for one matching accelerator candidate.
/// One row of a [`ShortcutResolution`]: its source, action and [`ShortcutDisposition`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ShortcutCandidate {
    /// Menu row or action registry.
    pub source: ShortcutSource,
    /// Stable action ID, or menu path for a menu row.
    pub identity: String,
    /// Shared command identity; a menu alias and its action have the same value.
    pub command: CommandIdentity,
    /// Current translated title.
    pub title: String,
    /// The original chord, matched using the platform's exact matcher.
    pub shortcut: Shortcut,
    /// Registration ownership; None denotes application scope.
    pub owner: Option<WindowId>,
    /// Gate and precedence decision within the accelerator tier.
    pub disposition: ShortcutDisposition,
}
/// One command's shortcut status, separate from whether the command can be invoked.
/// Computed by [`command_entries_in`] with the resolver runtime dispatch uses
/// ([`resolve_shortcut`]), so a shadowed chord reads the same in help as at a key press.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShortcutStatus {
    /// Decision from the same resolver used by runtime dispatch.
    pub disposition: ShortcutDisposition,
    /// Winning command, if any. Menu aliases retain their action identity.
    pub winner: Option<CommandIdentity>,
    /// Current winner title for explanations without another registry lookup.
    pub winner_title: Option<String>,
    /// Localized explanation when a shortcut is shadowed or editor-owned.
    pub explanation: Option<String>,
}
/// Read-only presentation snapshot shared by action palettes and shortcut help.
/// Never authoritative state. Reads and invocations resolve current owners; no
/// callback or widget handle is stored in the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEntry {
    /// Stable identity; command-backed menu rows do not duplicate action entries.
    pub identity: CommandIdentity,
    /// Current title.
    pub title: String,
    /// Original shortcut; formatting belongs to the platform shortcut formatter.
    pub shortcut: Option<Shortcut>,
    /// Declared gate. Focused-editor acceptance is not inferred from this value.
    pub enabled: bool,
    /// Current checked state.
    pub checked: bool,
    /// Search aliases from the action registry.
    pub keywords: Vec<String>,
    /// Accelerator reachability, independent of direct invocation availability.
    pub shortcut_status: Option<ShortcutStatus>,
    window: WindowId,
}
impl CommandEntry {
    /// Whether this entry can be invoked from a command palette. Edit roles are
    /// informational: the palette does not guess which editor should receive them.
    pub fn can_invoke(&self) -> bool {
        self.enabled
            && !matches!(self.identity, CommandIdentity::MenuRole(role) if role.is_edit_role())
    }
    /// Re-resolve this identity in its receiving window and recheck current gates.
    /// Retained rows cannot invoke removed commands. Replacements follow the same
    /// identity, as with ActionHandle; shortcut shadowing does not disable a command.
    ///
    /// Cost: each call rebuilds the window's full command record set (the menu
    /// walk plus every registered action) to find this identity. Meant for one
    /// activation per user gesture, not for invoking entries in a loop.
    pub fn invoke(&self) -> bool {
        let _context = commands::ActionWindowContext::enter(self.window);
        records(self.window, None)
            .into_iter()
            .find(|r| {
                r.entry.identity == self.identity
                    && r.eligible_for_window(self.window)
                    && r.entry.can_invoke()
            })
            .is_some_and(|r| (r.invoke)())
    }
}
impl fmt::Display for CommandEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.title)?;
        if let Some(shortcut) = &self.shortcut {
            // Three spaces: the palette row's hint gap.
            write!(f, "   {shortcut}")?;
        }
        if let Some(status) = &self.shortcut_status {
            if let Some(explanation) = &status.explanation {
                write!(f, " [{explanation}]")?;
            }
        }
        Ok(())
    }
}

/// Accelerator inspection: what the window's accelerator step would do with one
/// key chord. A chord outside the accelerator tier
/// ([`Shortcut::accelerator_tier`]) selects nothing; its candidates are listed
/// as [`ShortcutDisposition::NotAccelerator`]. Focus, IME, repeat and modal
/// routing remain owned by the runtime; a selected candidate is not a claim
/// about arbitrary widget handlers.
pub struct ShortcutResolution {
    candidates: Vec<ShortcutCandidate>,
    focused_edit: Option<openapp_platform::EditCommand>,
    invoke: Option<Rc<dyn Fn() -> bool>>,
}
impl ShortcutResolution {
    /// Known edit command; acceptance belongs to the focused editor.
    pub fn focused_edit_command(&self) -> Option<openapp_platform::EditCommand> {
        self.focused_edit
    }
    /// All matching candidates, including unavailable and shadowed definitions.
    pub fn candidates(&self) -> &[ShortcutCandidate] {
        &self.candidates
    }
    /// Candidate selected by the runtime's accelerator tier.
    pub fn selected(&self) -> Option<&ShortcutCandidate> {
        self.candidates
            .iter()
            .find(|c| c.disposition == ShortcutDisposition::Selected)
    }
    /// Framework dispatch door. Resolve freshly; inspection never invokes it.
    #[doc(hidden)]
    pub fn invoke_selected(&self) -> bool {
        self.invoke.as_ref().is_some_and(|invoke| invoke())
    }
}

struct Record {
    entry: CommandEntry,
    source: ShortcutSource,
    diagnostic_identity: String,
    owner: Option<WindowId>,
    local_shadow: bool,
    invoke: Rc<dyn Fn() -> bool>,
}
impl Record {
    fn eligible_for_window(&self, window: WindowId) -> bool {
        self.owner.is_none_or(|owner| owner == window) && !self.local_shadow
    }
}
fn matches_query(shortcut: Option<&Shortcut>, chord: Option<(&Key, Modifiers)>) -> bool {
    chord.is_none_or(|(key, modifiers)| {
        shortcut.is_some_and(|s| {
            s.matches(
                key,
                modifiers,
                openapp_geo::Platform::current(),
                ModifierMatch::Exact,
            )
        })
    })
}
fn records(window: WindowId, chord: Option<(&Key, Modifiers)>) -> Vec<Record> {
    let _context = commands::ActionWindowContext::enter(window);
    fn menus(
        items: &[MenuItem],
        path: &str,
        window: WindowId,
        chord: Option<(&Key, Modifiers)>,
        out: &mut Vec<Record>,
    ) {
        for (index, item) in items.iter().enumerate() {
            let path = format!("{path}.{index}");
            if let Some(def) = item.submenu_def() {
                menus(&def.items, &path, window, chord, out);
                continue;
            }
            if let Some(rows) = item.submenu_dynamic_items() {
                menus(&rows, &path, window, chord, out);
                continue;
            }
            let shortcut = item.accelerator();
            if !matches_query(shortcut.as_ref(), chord) {
                continue;
            }
            let identity = match item {
                MenuItem::Command { id, .. } => CommandIdentity::Action(id.clone()),
                MenuItem::Action { id, .. } => CommandIdentity::MenuAction(id.clone()),
                MenuItem::Predefined(role) => CommandIdentity::MenuRole(*role),
                _ => continue,
            };
            let keywords = item
                .command_id()
                .and_then(|id| commands::action_in(id, window))
                .map(|a| a.keywords)
                .unwrap_or_default();
            let entry = CommandEntry {
                identity,
                title: item.label().unwrap_or_default(),
                shortcut,
                enabled: item.is_enabled(),
                checked: item.is_checked(),
                keywords,
                shortcut_status: None,
                window,
            };
            let item = item.clone();
            out.push(Record {
                entry,
                source: ShortcutSource::Menu,
                diagnostic_identity: path,
                owner: Some(window),
                local_shadow: false,
                invoke: Rc::new(move || {
                    let _context = commands::ActionWindowContext::enter(window);
                    item.activate()
                }),
            });
        }
    }
    let mut out = vec![];
    if let Some(menu) = menu::registry::get_menu_bar(window) {
        menus(&menu.items, "menu", window, chord, &mut out);
    }
    let mut actions = commands::registered_actions();
    let local: HashSet<_> = actions
        .iter()
        .filter(|a| a.owner_window == Some(window))
        .map(|a| a.id.clone())
        .collect();
    actions.sort_by(|a, b| {
        b.owner_window
            .is_some()
            .cmp(&a.owner_window.is_some())
            .then_with(|| a.id.as_str().cmp(b.id.as_str()))
    });
    for action in actions {
        if chord.is_none()
            && (action.owner_window.is_some_and(|owner| owner != window)
                || (action.owner_window.is_none() && local.contains(&action.id)))
        {
            continue;
        }
        if !matches_query(action.shortcut.as_ref(), chord) {
            continue;
        }
        let id = action.id.clone();
        let entry = CommandEntry {
            identity: CommandIdentity::Action(id.clone()),
            title: action.title.get(),
            shortcut: action.shortcut.clone(),
            enabled: action.is_enabled(),
            checked: action.is_checked(),
            keywords: action.keywords.clone(),
            shortcut_status: None,
            window,
        };
        out.push(Record {
            entry,
            source: ShortcutSource::Action,
            diagnostic_identity: id.as_str().into(),
            owner: action.owner_window,
            local_shadow: action.owner_window.is_none() && local.contains(&id),
            invoke: Rc::new(move || commands::run_action_in(&id, window)),
        });
    }
    out
}
fn resolve_records(
    window: WindowId,
    rows: &[Record],
    key: &Key,
    modifiers: Modifiers,
) -> ShortcutResolution {
    let mut result = ShortcutResolution {
        candidates: vec![],
        invoke: None,
        focused_edit: openapp_platform::EditCommand::from_key(
            key,
            modifiers,
            openapp_geo::Platform::current(),
        ),
    };
    // The runtime offers only these chords to the accelerator step; every
    // other key press belongs to the focused widget.
    let in_tier = Shortcut::accelerator_tier(key, modifiers, openapp_geo::Platform::current());
    for row in rows {
        let Some(shortcut) = row.entry.shortcut.as_ref().filter(|s| {
            s.matches(
                key,
                modifiers,
                openapp_geo::Platform::current(),
                ModifierMatch::Exact,
            )
        }) else {
            continue;
        };
        let disposition = if row.owner.is_some_and(|owner| owner != window) {
            ShortcutDisposition::OtherWindow
        } else if row.local_shadow {
            ShortcutDisposition::Shadowed
        } else if !in_tier {
            ShortcutDisposition::NotAccelerator
        } else if matches!(row.entry.identity, CommandIdentity::MenuRole(role) if role.is_edit_role())
        {
            ShortcutDisposition::FocusedEditor
        } else if !row.entry.enabled {
            ShortcutDisposition::Disabled
        } else if result.invoke.is_some() {
            ShortcutDisposition::Shadowed
        } else {
            result.invoke = Some(row.invoke.clone());
            ShortcutDisposition::Selected
        };
        result.candidates.push(ShortcutCandidate {
            source: row.source,
            identity: row.diagnostic_identity.clone(),
            command: row.entry.identity.clone(),
            title: row.entry.title.clone(),
            shortcut: shortcut.clone(),
            owner: row.owner,
            disposition,
        });
    }
    result
}
/// Resolve what a press of this chord in `window` runs, without running it.
///
/// Candidates are every menu row and registered action whose shortcut matches
/// the chord, in dispatch order: the window's installed menu rows (in menu
/// order), then the window's own actions, then application actions, the last
/// two in id order. The first candidate that is eligible is
/// [`ShortcutDisposition::Selected`]; the runtime's accelerator step runs
/// exactly that one. A chord outside the accelerator tier
/// ([`Shortcut::accelerator_tier`]) is never offered to that step, so nothing is
/// selected and every candidate reads [`ShortcutDisposition::NotAccelerator`].
///
/// Tracked reads include initial menu installation, dynamic rows, registration
/// and live gates.
pub fn resolve_shortcut(window: WindowId, key: &Key, modifiers: Modifiers) -> ShortcutResolution {
    resolve_records(
        window,
        &records(window, Some((key, modifiers))),
        key,
        modifiers,
    )
}
/// Project effective commands and menu-only entries for one window. Collection,
/// ordering and shortcut decisions are shared with runtime dispatch. Menu aliases
/// are deduplicated by command identity; disabled commands remain discoverable.
/// The result is a presentation snapshot, not a second registry or writable model.
///
/// Cost: one record collection, then one shortcut resolution over all rows per
/// DISTINCT shortcut (O(shortcuts × rows)); fine at palette scale, so rebuild
/// it when the palette opens or its registry revision changes, not per frame.
pub fn command_entries_in(window: WindowId) -> Vec<CommandEntry> {
    let rows = records(window, None);
    let mut preferred: HashMap<CommandIdentity, usize> = HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        if row.eligible_for_window(window) {
            let previous = preferred.entry(row.entry.identity.clone()).or_insert(index);
            if !rows[*previous].entry.enabled && row.entry.enabled {
                *previous = index;
            }
        }
    }
    let mut entries = vec![];
    let mut resolutions = HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        if preferred.get(&row.entry.identity) != Some(&index) {
            continue;
        }
        let mut entry = row.entry.clone();
        if let Some(shortcut) = &entry.shortcut {
            let resolution = resolutions.entry(shortcut.clone()).or_insert_with(|| {
                resolve_records(window, &rows, &shortcut.key, shortcut.modifiers)
            });
            let selected = resolution.selected();
            let disposition = if selected.is_some_and(|s| s.command == entry.identity) {
                ShortcutDisposition::Selected
            } else {
                resolution
                    .candidates()
                    .iter()
                    .find(|c| {
                        c.command == entry.identity
                            && c.source == row.source
                            && c.owner == row.owner
                    })
                    .map(|c| c.disposition)
                    .unwrap_or(ShortcutDisposition::Shadowed)
            };
            let explanation = match disposition {
                ShortcutDisposition::Shadowed => {
                    let label = crate::menu_word(&crate::MenuWord::ShortcutShadowed);
                    Some(
                        selected
                            .map_or(label.clone(), |winner| format!("{label}: {}", winner.title)),
                    )
                }
                ShortcutDisposition::FocusedEditor => {
                    Some(crate::menu_word(&crate::MenuWord::ShortcutFocusedEditor))
                }
                ShortcutDisposition::NotAccelerator => {
                    Some(crate::menu_word(&crate::MenuWord::ShortcutUnavailable))
                }
                _ => None,
            };
            entry.shortcut_status = Some(ShortcutStatus {
                disposition,
                winner: selected.map(|c| c.command.clone()),
                winner_title: selected.map(|c| c.title.clone()),
                explanation,
            });
        }
        entries.push(entry);
    }
    entries.sort_by(|a, b| {
        a.title
            .cmp(&b.title)
            .then_with(|| a.identity.to_string().cmp(&b.identity.to_string()))
    });
    entries
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActionDef, ActionScopeExt};
    use openapp_signals::{Event, SignalRuntime, SignalScope};
    use std::cell::Cell;
    #[test]
    fn menu_precedence_disabled_fallback_and_foreign_windows_share_dispatch() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            let calls = Rc::new(Cell::new(0));
            let chord = Shortcut::new(Modifiers::ACCELERATOR, Key::Character("j".into()));
            let count = calls.clone();
            scope.action(
                ActionDef::new("diagnostic.action", "Action").shortcut(chord.clone()),
                move || count.set(count.get() + 1),
            );
            let other = WindowId::from_raw(std::num::NonZeroU64::new(991).unwrap());
            scope.action(
                ActionDef::new("diagnostic.foreign", "Foreign")
                    .owner_window(other)
                    .shortcut(chord.clone()),
                || panic!("foreign action invoked"),
            );
            let sink = Event::new();
            let count = calls.clone();
            let _subscription = sink.subscribe(move |_| count.set(count.get() + 10));
            let menu_enabled = openapp_signals::Signal::new(true);
            let row = MenuItem::item("Menu", Some(chord.clone()), "diagnostic.menu", sink)
                .enabled_when(menu_enabled.clone());
            menu::registry::register_menu_bar(
                WindowId::MAIN,
                crate::MenuDef::new("Menu", vec![row]),
            );
            let resolution = resolve_shortcut(WindowId::MAIN, &chord.key, chord.modifiers);
            assert_eq!(resolution.selected().unwrap().source, ShortcutSource::Menu);
            assert!(resolution
                .candidates()
                .iter()
                .any(|c| c.disposition == ShortcutDisposition::OtherWindow));
            assert_eq!(calls.get(), 0);
            resolution.invoke_selected();
            SignalRuntime::flush();
            assert_eq!(calls.get(), 10);
            menu_enabled.set(false);
            let resolution = resolve_shortcut(WindowId::MAIN, &chord.key, chord.modifiers);
            assert_eq!(
                resolution.selected().unwrap().source,
                ShortcutSource::Action
            );
            resolution.invoke_selected();
            SignalRuntime::flush();
            assert_eq!(calls.get(), 11);
            assert!(resolution
                .candidates()
                .iter()
                .any(|candidate| candidate.disposition == ShortcutDisposition::Disabled));
            menu::registry::clear_menu_bar(WindowId::MAIN);
        });
    }
    /// A chord the runtime's accelerator step never considers (no
    /// accelerator-class modifier, not a function-row key) is never reported
    /// as the one a key press runs; a function-row key needs no modifier.
    #[test]
    fn a_chord_outside_the_accelerator_tier_is_never_selected() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            let alt_j = Shortcut::new(Modifiers::ALT, Key::Character("j".into()));
            scope.action(
                ActionDef::new("tier.alt", "Alt chord").shortcut(alt_j.clone()),
                || {},
            );
            scope.action(
                ActionDef::new("tier.function", "Function key")
                    .shortcut(Shortcut::new(Modifiers::NONE, Key::F5)),
                || {},
            );
            let resolution = resolve_shortcut(WindowId::MAIN, &alt_j.key, alt_j.modifiers);
            assert!(
                resolution.selected().is_none(),
                "no key press runs an Alt chord from the accelerator step"
            );
            assert!(!resolution.invoke_selected());
            assert_eq!(
                resolution
                    .candidates()
                    .iter()
                    .map(|c| c.disposition)
                    .collect::<Vec<_>>(),
                [ShortcutDisposition::NotAccelerator],
                "the candidate is still listed, with the reason"
            );
            let entries = command_entries_in(WindowId::MAIN);
            let status = |id: &str| {
                entries
                    .iter()
                    .find(|e| e.identity == CommandIdentity::Action(id.into()))
                    .and_then(|e| e.shortcut_status.clone())
                    .expect("a command with a shortcut has a status")
            };
            let alt = status("tier.alt");
            assert_eq!(alt.disposition, ShortcutDisposition::NotAccelerator);
            assert_eq!(alt.winner, None);
            assert_eq!(
                alt.explanation.as_deref(),
                Some("Shortcut unavailable"),
                "help says that the chord runs nothing"
            );
            assert_eq!(
                status("tier.function").disposition,
                ShortcutDisposition::Selected
            );
            assert!(resolve_shortcut(WindowId::MAIN, &Key::F5, Modifiers::NONE)
                .selected()
                .is_some());
        });
    }
}

openapp_geo::reflexive_eq!(
    CommandEntry,
    CommandIdentity,
    ShortcutStatus,
    ShortcutSource,
    ShortcutDisposition
);
