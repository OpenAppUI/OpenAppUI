//! dbusmenu's wire layout is a Send snapshot; callbacks stay on the UI thread.

use crate::{MenuDef, MenuItem};
use openapp_platform::linux::bus::MainThreadSender;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zbus::zvariant::{OwnedValue, Value};

#[derive(Clone)]
pub(crate) struct Node {
    pub id: i32,
    label: String,
    enabled: bool,
    checked: Option<bool>,
    separator: bool,
    submenu: bool,
    children: Vec<Node>,
}

pub(crate) type Actions = HashMap<i32, Rc<dyn Fn()>>;
pub(crate) struct Snapshot {
    pub revision: u32,
    pub root: Node,
}
pub(crate) type SharedMenu = Arc<Mutex<Snapshot>>;
pub(crate) type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

fn native_label(label: &str) -> String {
    crate::menu_spec::native_label(label, Some('_'))
}

impl Node {
    fn properties(&self, names: &[String]) -> HashMap<String, OwnedValue> {
        let string = |s: &str| Value::from(s).try_to_owned().expect("string variant");
        let mut props = HashMap::from([
            ("label".into(), string(&native_label(&self.label))),
            ("enabled".into(), OwnedValue::from(self.enabled)),
            ("visible".into(), OwnedValue::from(true)),
        ]);
        if self.separator {
            props.insert("type".into(), string("separator"));
        }
        if self.submenu {
            props.insert("children-display".into(), string("submenu"));
        }
        if let Some(checked) = self.checked {
            props.insert("toggle-type".into(), string("checkmark"));
            props.insert("toggle-state".into(), OwnedValue::from(i32::from(checked)));
        }
        if !names.is_empty() {
            props.retain(|key, _| names.contains(key));
        }
        props
    }
    fn find(&self, id: i32) -> Option<&Self> {
        if self.id == id {
            Some(self)
        } else {
            self.children.iter().find_map(|child| child.find(id))
        }
    }
    fn layout(&self, depth: i32, names: &[String]) -> Layout {
        let children = if depth == 0 {
            Vec::new()
        } else {
            self.children
                .iter()
                .map(|child| {
                    Value::new(child.layout(if depth < 0 { -1 } else { depth - 1 }, names))
                        .try_to_owned()
                        .expect("typed menu layout")
                })
                .collect()
        };
        (self.id, self.properties(names), children)
    }
    fn collect_ids(&self, ids: &mut Vec<i32>) {
        ids.push(self.id);
        for child in &self.children {
            child.collect_ids(ids);
        }
    }
}

/// Materialize signals once on main. IDs are monotonically allocated so a
/// queued click on an old layout cannot accidentally invoke a replacement row.
pub(crate) fn plan(
    menu: Option<&MenuDef>,
    next_id: &mut i32,
) -> Result<(Node, Actions), openapp_platform::PlatformError> {
    use crate::menu_spec::{native_item_spec, NativeAction, NativeSubmenu};
    fn rows(
        items: &[MenuItem],
        next: &mut i32,
        actions: &mut Actions,
    ) -> Result<Vec<Node>, openapp_platform::PlatformError> {
        items
            .iter()
            .map(|item| {
                let spec = native_item_spec(item);
                let id = *next;
                *next = next.checked_add(1).ok_or_else(|| {
                    openapp_platform::PlatformError::MenuCreation {
                        message: "native menu id exhausted".into(),
                    }
                })?;
                let checked = spec.checkable.then_some(spec.checked);
                let submenu = spec.submenu.is_some();
                let children = match spec.submenu {
                    Some(NativeSubmenu::Static(def)) => rows(&def.items, next, actions)?,
                    Some(NativeSubmenu::Dynamic(item)) => rows(
                        &item.submenu_dynamic_items().unwrap_or_default(),
                        next,
                        actions,
                    )?,
                    Some(NativeSubmenu::Rows(_)) | None => Vec::new(),
                };
                let action: Option<Rc<dyn Fn()>> = match spec.action {
                    NativeAction::Keyed(item) | NativeAction::DeferredKeyed(item) => {
                        Some(Rc::new(move || {
                            item.activate();
                        }))
                    }
                    NativeAction::RunCommand(command) => Some(Rc::new(move || {
                        crate::commands::run_action(&command);
                    })),
                    NativeAction::Role(role) => Some(Rc::new(move || {
                        crate::menu::dispatch_menu_role(role);
                        openapp_platform::wake_event_loop();
                    })),
                    NativeAction::Selector(_) => {
                        if let MenuItem::Predefined(role) = item {
                            let role = *role;
                            Some(Rc::new(move || {
                                crate::menu::dispatch_menu_role(role);
                                openapp_platform::wake_event_loop();
                            }))
                        } else {
                            None
                        }
                    }
                    NativeAction::None => None,
                };
                if let Some(action) = action {
                    actions.insert(id, action);
                }
                Ok(Node {
                    id,
                    label: spec.title,
                    enabled: spec.enabled,
                    checked,
                    separator: spec.separator,
                    submenu,
                    children,
                })
            })
            .collect()
    }
    let mut actions = HashMap::new();
    let children = match menu {
        Some(menu) => {
            crate::menu_spec::validate_menu(&menu.items)?;
            rows(&menu.items, next_id, &mut actions)?
        }
        None => Vec::new(),
    };
    Ok((
        Node {
            id: 0,
            label: String::new(),
            enabled: true,
            checked: None,
            separator: false,
            submenu: true,
            children,
        },
        actions,
    ))
}

pub(crate) struct DbusMenu {
    pub snapshot: SharedMenu,
    pub sender: MainThreadSender<super::tray::Event>,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl DbusMenu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        4
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> zbus::fdo::Result<(u32, Layout)> {
        let snapshot = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
        let node = snapshot
            .root
            .find(parent_id)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("unknown menu item".into()))?;
        Ok((
            snapshot.revision,
            node.layout(recursion_depth, &property_names),
        ))
    }
    fn get_group_properties(
        &self,
        mut ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let snapshot = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
        if ids.is_empty() {
            snapshot.root.collect_ids(&mut ids);
        }
        ids.into_iter()
            .filter_map(|id| {
                snapshot
                    .root
                    .find(id)
                    .map(|node| (id, node.properties(&property_names)))
            })
            .collect()
    }
    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<OwnedValue> {
        self.snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .root
            .find(id)
            .and_then(|node| node.properties(&[]).remove(name))
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("unknown menu property".into()))
    }
    fn event(
        &self,
        id: i32,
        event_id: &str,
        _data: OwnedValue,
        _timestamp: u32,
    ) -> zbus::fdo::Result<()> {
        let valid = self
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .root
            .find(id)
            .is_some_and(|node| node.enabled);
        if !valid {
            return Err(zbus::fdo::Error::InvalidArgs(
                "unknown or disabled menu item".into(),
            ));
        }
        if event_id == "clicked" && !self.sender.send(super::tray::Event::Menu(id)) {
            return Err(zbus::fdo::Error::Failed("menu queue unavailable".into()));
        }
        Ok(())
    }
    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        events
            .into_iter()
            .filter_map(|(id, event, data, time)| {
                self.event(id, &event, data, time).err().map(|_| id)
            })
            .collect()
    }
    fn about_to_show(&self, id: i32) -> zbus::fdo::Result<bool> {
        if self
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .root
            .find(id)
            .is_some()
        {
            Ok(false)
        } else {
            Err(zbus::fdo::Error::InvalidArgs("unknown menu item".into()))
        }
    }
    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (
            Vec::new(),
            ids.into_iter()
                .filter(|id| self.about_to_show(*id).is_err())
                .collect(),
        )
    }
}

#[cfg(test)]
pub(crate) fn labels_for_test(
    menu: &MenuDef,
) -> Result<Vec<String>, openapp_platform::PlatformError> {
    let (root, _) = plan(Some(menu), &mut 1)?;
    Ok(root
        .children
        .iter()
        .map(|node| native_label(&node.label))
        .collect())
}
