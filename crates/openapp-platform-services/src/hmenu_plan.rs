//! Pure bounded Windows menu planning, shared by bars and popup/tray hosts.
#![cfg_attr(not(windows), allow(dead_code))]
use crate::menu::{MenuDef, MenuItem};
use crate::menu_spec::{native_item_spec, NativeSubmenu};
use openapp_geo::Platform;
use openapp_platform::PlatformError;

pub(crate) struct Row {
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) checked: bool,
    pub(crate) separator: bool,
    pub(crate) item: MenuItem,
    pub(crate) children: Option<Vec<Row>>,
}
fn error(reason: &str) -> PlatformError {
    PlatformError::MenuCreation {
        message: reason.into(),
    }
}
fn label(title: &str) -> String {
    crate::menu_spec::native_label(title, Some('&'))
}
pub(crate) fn plan(def: &MenuDef, platform: Platform) -> Result<Vec<Row>, PlatformError> {
    fn rows(items: &[MenuItem], platform: Platform) -> Result<Vec<Row>, PlatformError> {
        items
            .iter()
            .map(|item| {
                let spec = native_item_spec(item);
                let shortcut = &spec.shortcut;
                let mut text = label(&spec.title);
                if let Some(shortcut) = shortcut {
                    text.push('\t');
                    text.push_str(&shortcut.display_for(platform));
                }
                let children = match spec.submenu {
                    Some(NativeSubmenu::Static(def)) => Some(rows(&def.items, platform)?),
                    Some(NativeSubmenu::Dynamic(item)) => Some(rows(
                        &item.submenu_dynamic_items().unwrap_or_default(),
                        platform,
                    )?),
                    Some(NativeSubmenu::Rows(_)) => {
                        return Err(error("application-only rows cannot enter Windows menus"))
                    }
                    None => None,
                };
                Ok(Row {
                    label: text,
                    enabled: spec.enabled,
                    checked: spec.checked,
                    separator: spec.separator,
                    item: item.clone(),
                    children,
                })
            })
            .collect()
    }
    crate::menu_spec::validate_menu(&def.items)?;
    rows(&def.items, platform)
}

// The canonical native-context carrier snapshots presentation only. Keep its
// typed row intact so the widget dispatch drain rechecks the original gates.
pub(crate) fn context_plan(
    items: &[crate::NativeContextItem],
    platform: Platform,
) -> Result<Vec<Row>, PlatformError> {
    crate::menu_spec::validate_context_menu(items)?;
    items
        .iter()
        .map(|item| {
            if !matches!(
                &item.item,
                MenuItem::Action {
                    checked: None,
                    side_opening: false,
                    ..
                }
            ) {
                return Err(error("native context menu requires flat unchecked actions"));
            }
            let mut text = label(&item.label);
            if let Some(shortcut) = &item.shortcut {
                text.push('\t');
                text.push_str(&shortcut.display_for(platform));
            }
            Ok(Row {
                label: text,
                enabled: item.enabled,
                checked: false,
                separator: false,
                item: item.item.clone(),
                children: None,
            })
        })
        .collect()
}

/// Native Windows row data for portable tests of the shared translator.
#[cfg(any(test, feature = "__test-support"))]
#[derive(Debug, PartialEq, Eq)]
pub struct WindowsMenuRowView {
    /// Win32 text including mnemonic and optional tab-separated accelerator.
    pub label: String,
    /// Current effective enabled state.
    pub enabled: bool,
    /// Current reactive checkmark.
    pub checked: bool,
    /// Whether this is a separator.
    pub separator: bool,
    /// Submenu rows, preserving Some(empty) for an empty submenu.
    pub children: Option<Vec<WindowsMenuRowView>>,
}
/// Observe the actual bounded planner without allocating any native resources.
#[cfg(any(test, feature = "__test-support"))]
pub fn windows_menu_rows_for_test(
    def: &MenuDef,
    platform: Platform,
) -> Result<Vec<WindowsMenuRowView>, PlatformError> {
    fn view(rows: Vec<Row>) -> Vec<WindowsMenuRowView> {
        rows.into_iter()
            .map(|r| WindowsMenuRowView {
                label: r.label,
                enabled: r.enabled,
                checked: r.checked,
                separator: r.separator,
                children: r.children.map(view),
            })
            .collect()
    }
    plan(def, platform).map(view)
}
