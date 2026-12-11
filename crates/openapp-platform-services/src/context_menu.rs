//! The process-global [`ContextMenuPolicy`] cell:
//! [`set_context_menu_policy`] + [`context_menu_policy`].
//!
//! Right-click menu presentation is keyed on
//! [`openapp_platform::ContextMenuPolicy`]: `PlatformNative` (the default —
//! a native menu on macOS and Windows) vs `InCanvas` (the Skia `ContextMenu`
//! popups — the opt-out, and the fallback where no native menu exists). This
//! module owns ONLY the policy storage; the widget layer reads it when it
//! presents a menu.
//!
//! # Separate from the menu-bar policy
//!
//! [`openapp_platform::MenuPolicy`] governs the menu BAR only. This cell is a
//! separate, independently-set policy: an app can keep the default in-canvas
//! menu bar while getting native right-click menus, and vice versa. The
//! storage shape + once-set semantics mirror the menu-bar policy cell in
//! `crate::menu`: the first call freezes the policy, same-policy repeats are
//! idempotent no-ops, and a conflicting policy is rejected with
//! [`PlatformError::ContextMenuPolicyConflict`].

#[cfg(test)]
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use openapp_platform::{ContextMenuPolicy, PlatformError};

use crate::menu::MenuItem;

// ─────────────────────────────────────────────────────────────────────────
// w5-193 — the ONE native-context-menu door
// ─────────────────────────────────────────────────────────────────────────

/// A single flattened context-menu item — the dependency-direction seam
/// between the widget layer and a host's native context menu.
///
/// `openapp-platform-services` cannot name the widget layer's menu widget, so
/// [`native_context_menu`] flattens each [`MenuItem`] row into this carrier;
/// the macOS backend (`crate::macos::context_menu`) translates it into an
/// `NSMenuItem`.
///
/// Constructed by literal over the four public fields (deliberately NOT
/// `#[non_exhaustive]`, which would forbid the cross-crate struct literal).
pub struct NativeContextItem {
    /// The item's displayed label.
    pub label: String,
    /// The optional keyboard shortcut, translated into a real AppKit key
    /// equivalent (bare key + explicit modifier mask) via the shared
    /// `crate::menu_spec::key_equivalent` translation.
    pub shortcut: Option<openapp_platform::Shortcut>,
    /// Whether the item is enabled. Honored verbatim (the macOS translator
    /// disables NSMenu's default autoenabling).
    pub enabled: bool,
    /// The canonical keyed row. Its identity, event and gates remain data through translation.
    pub item: MenuItem,
}

/// Whether THIS host presents context menus natively — the one place the
/// per-host answer lives. macOS has `NSMenu` and Windows has `HMENU`;
/// other hosts use the in-canvas `Popup<Menu>`.
const HOST_HAS_NATIVE_CONTEXT_MENU: bool = cfg!(any(target_os = "macos", windows));

/// **The ONE native-context-menu door.** The flattened native items
/// for `items` when the host presents this menu natively; `None` when the
/// widget mounts its in-canvas popup instead.
///
/// `Some` only when all three hold:
/// - the host HAS a native context menu (macOS or Windows) — [`context_menu_policy`]
///   alone does not say so: its implicit default is
///   [`ContextMenuPolicy::PlatformNative`] on every host;
/// - the app's policy is [`ContextMenuPolicy::PlatformNative`];
/// - every row is a flat, unchecked, non-side-opening
///   [`MenuItem::Action`] (the native seam is flat-only: a separator,
///   submenu or checkmark routes the whole menu in-canvas).
///
/// Native selection queues canonical row data until the existing widget
/// dispatch drain. A widget calls this door without branching on the host.
pub fn native_context_menu(items: &[MenuItem]) -> Option<Vec<NativeContextItem>> {
    if context_menu_policy() != ContextMenuPolicy::PlatformNative {
        return None;
    }
    if !HOST_HAS_NATIVE_CONTEXT_MENU {
        openapp_trace::event!("context_menu::platform_native::degraded_to_in_canvas", "platform" => std::env::consts::OS);
        return None;
    }
    flat_native_items(items)
}

fn flat_native_items(items: &[MenuItem]) -> Option<Vec<NativeContextItem>> {
    items
        .iter()
        .map(|item| {
            let MenuItem::Action {
                label,
                shortcut,
                checked: None,
                side_opening: false,
                ..
            } = item
            else {
                return None;
            };
            Some(NativeContextItem {
                label: label.peek(),
                shortcut: shortcut.clone(),
                enabled: item.is_enabled(),
                item: item.clone(),
            })
        })
        .collect()
}

thread_local! { static PENDING_KEYED_CONTEXT_ITEMS: std::cell::RefCell<Vec<(openapp_platform::WindowId, MenuItem)>> = const { std::cell::RefCell::new(Vec::new()) }; }
// Typed records preserve the native tracking-loop re-entrancy contract; execution stays at the existing widget dispatch drain.
#[cfg(any(test, target_os = "macos", windows))]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn queue_native_context_item(item: MenuItem, window: openapp_platform::WindowId) {
    openapp_platform::__private::register_window_close_hook(discard_native_context_items);
    PENDING_KEYED_CONTEXT_ITEMS.with(|pending| pending.borrow_mut().push((window, item)));
}
/// Take queued native selections for the widget runtime's existing dispatch boundary.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn take_native_context_items() -> Vec<MenuItem> {
    PENDING_KEYED_CONTEXT_ITEMS.with(|pending| {
        std::mem::take(&mut *pending.borrow_mut())
            .into_iter()
            .map(|(_, item)| item)
            .collect()
    })
}

/// Drain only the receiving window's native selections. A different window's
/// frame cannot steal an activation while native tracking unwinds.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn take_native_context_items_for(window: openapp_platform::WindowId) -> Vec<MenuItem> {
    PENDING_KEYED_CONTEXT_ITEMS.with(|pending| {
        let mut pending = pending.borrow_mut();
        let (owned, others): (Vec<_>, Vec<_>) = std::mem::take(&mut *pending)
            .into_iter()
            .partition(|(owner, _)| *owner == window);
        *pending = others;
        owned.into_iter().map(|(_, item)| item).collect()
    })
}
#[cfg(any(test, target_os = "macos", windows))]
fn discard_native_context_items(window: openapp_platform::WindowId) {
    drop(take_native_context_items_for(window));
}

// ─────────────────────────────────────────────────────────────────────────
// ContextMenuPolicy storage — app-global one-shot setter (mirrors
// `crate::menu::policy_cell`)
// ─────────────────────────────────────────────────────────────────────────

/// Process-global storage cell for the current [`ContextMenuPolicy`].
///
/// `OnceLock<Mutex<Option<ContextMenuPolicy>>>` shape gives:
///
/// - One-shot init via `OnceLock` for the outer cell (zero-cost
///   read after first init).
/// - `Mutex<Option<ContextMenuPolicy>>` interior so
///   [`set_context_menu_policy`] can write once + subsequent same-policy
///   calls are idempotent + a conflicting policy returns an error rather
///   than panicking.
///
/// The implicit default when no `set_context_menu_policy` has been called
/// is [`ContextMenuPolicy::PlatformNative`].
fn context_menu_policy_cell() -> &'static Mutex<Option<ContextMenuPolicy>> {
    static CELL: OnceLock<Mutex<Option<ContextMenuPolicy>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

/// Read the currently-installed [`ContextMenuPolicy`], or
/// [`ContextMenuPolicy::PlatformNative`] if [`set_context_menu_policy`]
/// has not been called.
///
/// Unlike the menu-bar cell's private `current_policy`, this getter is
/// public: the widget-layer context-menu chokepoint (CM-5) dispatches on
/// it from a different crate.
pub fn context_menu_policy() -> ContextMenuPolicy {
    *context_menu_policy_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .unwrap_or(&ContextMenuPolicy::PlatformNative)
}

/// Install the application-global [`ContextMenuPolicy`].
///
/// First call freezes the policy; subsequent calls with the SAME policy
/// are idempotent no-ops; calls with a DIFFERENT policy return
/// [`PlatformError::ContextMenuPolicyConflict`] (error rather than panic
/// so production code can recover gracefully) — the exact once-set
/// semantics of [`crate::menu`]'s `set_menu_policy` (Path A).
///
/// Set once before the first context menu opens. Reading the policy via
/// [`context_menu_policy`] does NOT freeze the cell — an unset cell keeps
/// reporting the implicit `PlatformNative` default and remains settable.
///
/// # Test-support reset
///
/// Tests covering policy-dispatch behavior call this function multiple
/// times across the test suite. The implementation honors an opt-in
/// reset under the `__test-support` feature via
/// `reset_context_menu_policy_for_test`.
pub fn set_context_menu_policy(policy: ContextMenuPolicy) -> Result<(), PlatformError> {
    let mut guard = context_menu_policy_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    match *guard {
        None => {
            *guard = Some(policy);
            Ok(())
        }
        Some(existing) if existing == policy => Ok(()),
        Some(existing) => Err(PlatformError::ContextMenuPolicyConflict {
            requested: policy,
            existing,
        }),
    }
}

/// Reset the process-global context-menu policy cell. Test-support only.
///
/// Tests for [`set_context_menu_policy`] / [`context_menu_policy`] need to
/// reset the once-set policy between cases; production code never calls
/// this.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn reset_context_menu_policy_for_test() {
    let mut guard = context_menu_policy_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    *guard = None;
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_platform_services::context_menu::policy",
        Affinity::AnyThread,
        &["openapp_platform_services::context_menu::context_menu_policy_cell::CELL"],
        reset_context_menu_policy_for_test,
    ))?;
    Ok(())
}

#[cfg(test)]
mod w5193_flat_conversion_tests {
    use super::*;
    use std::cell::Cell;

    fn row(label: &str, hits: Rc<Cell<u32>>) -> MenuItem {
        {
            let __u48_label = label.to_string();
            let __u48_shortcut = None;
            let __u48_callback = move || hits.set(hits.get() + 1);
            let __u48_sink = openapp_signals::Event::new();
            __u48_sink.listen(move |_| __u48_callback());
            MenuItem::item(
                __u48_label,
                __u48_shortcut,
                "u48.fixture.crates.openapp-platform-services.src.context_menu.rs:208",
                __u48_sink,
            )
        }
    }

    /// Every flat row converts with its label and enabled state, and the
    /// keyed row reaches its local event only when enabled.
    #[test]
    fn flat_rows_convert_and_route_their_callbacks() {
        openapp_test_worker::on_main(|| {
            let hits = Rc::new(Cell::new(0));
            let items = [
                row("alpha", Rc::clone(&hits)),
                row("beta", Rc::clone(&hits)).enabled_when(openapp_signals::Signal::new(false)),
            ];
            let native = flat_native_items(&items).expect("two flat actions convert");
            let labels: Vec<_> = native
                .iter()
                .map(|i| (i.label.as_str(), i.enabled))
                .collect();
            assert_eq!(labels, [("alpha", true), ("beta", false)]);
            assert!(native[0].item.activate());
            assert!(!native[1].item.activate());
            openapp_signals::SignalRuntime::flush();
            assert_eq!(hits.get(), 1, "only the enabled keyed row fires");
        });
    }

    /// The door's two gates: the `InCanvas` policy refuses on every host; the
    /// `PlatformNative` default answers exactly where the host has a native
    /// menu (the policy's default alone is `PlatformNative` everywhere).
    #[test]
    fn the_door_answers_by_host_and_policy() {
        openapp_test_worker::on_main(|| {
            reset_context_menu_policy_for_test();
            let items = [row("alpha", Rc::default())];
            assert_eq!(
                context_menu_policy(),
                ContextMenuPolicy::PlatformNative,
                "setup: the default"
            );
            assert_eq!(
                native_context_menu(&items).is_some(),
                HOST_HAS_NATIVE_CONTEXT_MENU,
                "under the default policy the door answers the host's capability"
            );
            set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("first set");
            assert!(native_context_menu(&items).is_none(), "InCanvas refuses");
            reset_context_menu_policy_for_test();
        });
    }

    /// A separator (or any non-flat row) routes the whole menu in-canvas.
    #[test]
    fn a_non_flat_row_refuses_the_native_menu() {
        openapp_test_worker::on_main(|| {
            let items = [row("alpha", Rc::default()), MenuItem::Separator];
            assert!(flat_native_items(&items).is_none());
        });
    }
}

#[cfg(test)]
#[test]
fn w606_registered_context_policy_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        *context_menu_policy_cell().lock().unwrap() = Some(ContextMenuPolicy::InCanvas);
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
        assert!(context_menu_policy_cell().lock().unwrap().is_none());
    });
}

#[cfg(test)]
#[test]
fn native_selection_queue_preserves_receiving_window_and_discards_closed_owners() {
    openapp_test_worker::on_main(|| {
        use openapp_platform::WindowId;
        let first = WindowId::MAIN;
        let second = WindowId::from_raw(std::num::NonZeroU64::new(994).unwrap());
        queue_native_context_item(MenuItem::command("queue.first"), first);
        queue_native_context_item(MenuItem::command("queue.second"), second);
        assert_eq!(take_native_context_items_for(first).len(), 1);
        assert!(take_native_context_items_for(first).is_empty());
        assert_eq!(take_native_context_items_for(second).len(), 1);
        queue_native_context_item(MenuItem::command("queue.closed"), second);
        openapp_platform::window::notify_window_close_observers_for_test_support(second);
        assert!(take_native_context_items_for(second).is_empty());
    });
}
