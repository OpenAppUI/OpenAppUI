// Copyright 2022 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.
//
// ── OPENAPP VENDORED PATCH (2026-07-12, round 7 rework) ─────────────────
// Upstream accesskit_macos 0.26.2 + TWO additions:
//
// 1. The event generator detects per-node GEOMETRY changes (bounding_box
//    deltas) in a TreeUpdate and posts ONE
//    `NSAccessibilityLayoutChangedNotification` per update, targeted at
//    the FOCUSED element (root fallback) with NO userInfo. Round 6
//    posted on the NSView with an `NSAccessibilityUIElementsKey` array —
//    both wrong: no engine posts scroll/layout notifications on the view
//    (WebKit/Chromium/Firefox all post on elements), and per the AppKit
//    header `NSAccessibilityUIElementsKey` marks elements VoiceOver
//    should treat as added/changed — i.e. a MOVE-FOCUS/re-announce
//    signal, which at scroll rate made VO thrash to the page group.
//
// 2. `Adapter::scroll_settled_event()` (surfaced on
//    `SubclassingAdapter`) — returns `QueuedEvents` that re-posts
//    `NSAccessibilityFocusedUIElementChangedNotification` on the
//    still-focused element, the one documented trigger that makes
//    VoiceOver re-read an element's frame (so its cursor highlight
//    re-anchors after content moved under it). The host runtime calls it
//    ONCE per scroll gesture (scroll-settle coalesced), never per frame.
//
// Remove this vendored copy (and the [patch.crates-io] entry in the
// workspace Cargo.toml) once the upstream PR lands. Search marker:
// OPENAPP-PATCH-LAYOUT-CHANGED.
// ────────────────────────────────────────────────────────────────────────

use accesskit::{Live, Role};
use accesskit_consumer::{FilterResult, Node, NodeId, TreeChangeHandler};
use hashbrown::HashSet;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::*;
use objc2_foundation::{NSMutableDictionary, NSNumber, NSString};
use std::{collections::VecDeque, rc::Rc};

use crate::{
    context::Context,
    filters::filter,
    node::{NodeWrapper, Value},
};

// OPENAPP-PATCH-LAYOUT-CHANGED (debug-only): opt-in live instrumentation,
// gated on the OPENAPP_AX_DEBUG env var. Lets a live smoke session read
// exactly which link of the geometry-notification chain fired.
fn ax_debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("OPENAPP_AX_DEBUG").is_some())
}

// This type is designed to be safe to create on a non-main thread
// and send to the main thread. This ability isn't yet used though.
pub(crate) enum QueuedEvent {
    Generic {
        node_id: NodeId,
        notification: &'static NSAccessibilityNotificationName,
    },
    NodeDestroyed(NodeId),
    // OPENAPP-PATCH-LAYOUT-CHANGED: one geometry notification per
    // TreeUpdate that changed any filtered node's bounding box. The
    // target element (focused node, root fallback) is resolved at raise
    // time — the tree is still mutably borrowed while the generator runs.
    LayoutChanged,
    Announcement {
        text: String,
        priority: NSAccessibilityPriorityLevel,
    },
}

impl QueuedEvent {
    fn live_region_announcement(node: &Node) -> Self {
        Self::Announcement {
            text: node.value().unwrap(),
            priority: if node.live() == Live::Assertive {
                NSAccessibilityPriorityLevel::NSAccessibilityPriorityHigh
            } else {
                NSAccessibilityPriorityLevel::NSAccessibilityPriorityMedium
            },
        }
    }

    fn raise(self, context: &Rc<Context>) {
        match self {
            Self::Generic {
                node_id,
                notification,
            } => {
                let platform_node = context.get_or_create_platform_node(node_id);
                unsafe { NSAccessibilityPostNotification(&platform_node, notification) };
            }
            Self::NodeDestroyed(node_id) => {
                if let Some(platform_node) = context.remove_platform_node(node_id) {
                    unsafe {
                        NSAccessibilityPostNotification(
                            &platform_node,
                            NSAccessibilityUIElementDestroyedNotification,
                        )
                    };
                }
            }
            // OPENAPP-PATCH-LAYOUT-CHANGED: element-targeted (focused
            // node, root fallback), NO userInfo — `UIElementsKey` is the
            // AppKit move-focus signal, the opposite of a silent
            // geometry hint. The tree borrow is read+released BEFORE the
            // post: posting can synchronously re-enter the platform
            // nodes, which borrow the same tree.
            Self::LayoutChanged => {
                let target = {
                    let tree = context.tree.borrow();
                    let state = tree.state();
                    state
                        .focus()
                        .filter(|node| filter(node) == FilterResult::Include)
                        .map(|node| node.id())
                        .unwrap_or_else(|| state.root().id())
                };
                if ax_debug() {
                    eprintln!("[ax-debug] POST LayoutChanged on element {target:?}");
                }
                let platform_node = context.get_or_create_platform_node(target);
                unsafe {
                    NSAccessibilityPostNotification(
                        &platform_node,
                        NSAccessibilityLayoutChangedNotification,
                    )
                };
            }
            Self::Announcement { text, priority } => {
                let view = match context.view.load() {
                    Some(view) => view,
                    None => {
                        return;
                    }
                };

                let window = match view.window() {
                    Some(window) => window,
                    None => {
                        return;
                    }
                };

                let mut user_info = NSMutableDictionary::<_, AnyObject>::new();
                let text = NSString::from_str(&text);
                unsafe {
                    user_info.setObject_forKey(
                        &*text,
                        ProtocolObject::from_ref(NSAccessibilityAnnouncementKey),
                    )
                };
                let priority = NSNumber::new_isize(priority.0);
                unsafe {
                    user_info.setObject_forKey(
                        &*priority,
                        ProtocolObject::from_ref(NSAccessibilityPriorityKey),
                    )
                };

                unsafe {
                    NSAccessibilityPostNotificationWithUserInfo(
                        &window,
                        NSAccessibilityAnnouncementRequestedNotification,
                        Some(&**user_info),
                    )
                };
            }
        }
    }
}

/// Events generated by a tree update.
#[must_use = "events must be explicitly raised"]
pub struct QueuedEvents {
    context: Rc<Context>,
    events: Vec<QueuedEvent>,
}

impl QueuedEvents {
    pub(crate) fn new(context: Rc<Context>, events: Vec<QueuedEvent>) -> Self {
        Self { context, events }
    }

    /// Raise all queued events synchronously.
    ///
    /// It is unknown whether accessibility methods on the view may be
    /// called while events are being raised. This means that any locks
    /// or runtime borrows required to access the adapter must not
    /// be held while this method is called.
    pub fn raise(self) {
        for event in self.events {
            event.raise(&self.context);
        }
    }
}

pub(crate) fn focus_event(node_id: NodeId) -> QueuedEvent {
    QueuedEvent::Generic {
        node_id,
        notification: unsafe { NSAccessibilityFocusedUIElementChangedNotification },
    }
}

pub(crate) struct EventGenerator {
    context: Rc<Context>,
    events: Vec<QueuedEvent>,
    text_changed: HashSet<NodeId>,
    selected_rows_changed: HashSet<NodeId>,
    // OPENAPP-PATCH-LAYOUT-CHANGED: count of filtered-Include nodes whose
    // bounding box changed in this update; >0 batches ONE LayoutChanged.
    moved: usize,
}

impl EventGenerator {
    pub(crate) fn new(context: Rc<Context>) -> Self {
        Self {
            context,
            events: Vec::new(),
            text_changed: HashSet::new(),
            selected_rows_changed: HashSet::new(),
            moved: 0,
        }
    }

    pub(crate) fn into_result(mut self) -> QueuedEvents {
        // OPENAPP-PATCH-LAYOUT-CHANGED: batch all geometry changes from
        // this update into ONE notification (AppKit posts LayoutChanged
        // once per layout pass, with the changed elements in userInfo).
        if ax_debug() {
            eprintln!(
                "[ax-debug] into_result: moved={} other_events={}",
                self.moved,
                self.events.len()
            );
        }
        if self.moved > 0 {
            self.events.push(QueuedEvent::LayoutChanged);
        }
        QueuedEvents::new(self.context, self.events)
    }

    fn remove_subtree(&mut self, node: &Node) {
        let mut to_remove = VecDeque::new();
        to_remove.push_back(*node);

        while let Some(node) = to_remove.pop_front() {
            for child in node.filtered_children(&filter) {
                to_remove.push_back(child);
            }

            self.events.push(QueuedEvent::NodeDestroyed(node.id()));
        }
    }

    fn insert_text_change_if_needed_parent(&mut self, node: Node) {
        if !node.supports_text_ranges() {
            return;
        }
        let id = node.id();
        if self.text_changed.contains(&id) {
            return;
        }
        // Text change events must come before selection change
        // events. It doesn't matter if text change events come
        // before other events.
        self.events.insert(
            0,
            QueuedEvent::Generic {
                node_id: id,
                notification: unsafe { NSAccessibilityValueChangedNotification },
            },
        );
        self.text_changed.insert(id);
    }

    fn insert_text_change_if_needed(&mut self, node: &Node) {
        if node.role() != Role::TextRun {
            return;
        }
        if let Some(node) = node.filtered_parent(&filter) {
            self.insert_text_change_if_needed_parent(node);
        }
    }

    fn enqueue_selected_rows_change_if_needed_parent(&mut self, node: Node) {
        let id = node.id();
        if self.selected_rows_changed.contains(&id) {
            return;
        }
        self.events.push(QueuedEvent::Generic {
            node_id: id,
            notification: unsafe { NSAccessibilitySelectedRowsChangedNotification },
        });
        self.selected_rows_changed.insert(id);
    }

    fn enqueue_selected_rows_change_if_needed(&mut self, node: &Node) {
        let wrapper = NodeWrapper(node);
        if !wrapper.is_item_like() {
            return;
        }
        if let Some(node) = node.selection_container(&filter) {
            self.enqueue_selected_rows_change_if_needed_parent(node);
        }
    }
}

impl TreeChangeHandler for EventGenerator {
    fn node_added(&mut self, node: &Node) {
        self.insert_text_change_if_needed(node);
        if filter(node) != FilterResult::Include {
            return;
        }
        if let Some(true) = node.is_selected() {
            self.enqueue_selected_rows_change_if_needed(node);
        }
        if node.value().is_some() && node.live() != Live::Off {
            self.events
                .push(QueuedEvent::live_region_announcement(node));
        }
    }

    fn node_updated(&mut self, old_node: &Node, new_node: &Node) {
        if old_node.raw_value() != new_node.raw_value() {
            self.insert_text_change_if_needed(new_node);
        }
        let old_filter_result = filter(old_node);
        let new_filter_result = filter(new_node);
        if new_filter_result != FilterResult::Include {
            if old_filter_result == FilterResult::Include && old_node.is_selected() == Some(true) {
                self.enqueue_selected_rows_change_if_needed(old_node);
            }
            if new_filter_result == FilterResult::ExcludeSubtree {
                self.remove_subtree(old_node);
            } else {
                self.events.push(QueuedEvent::NodeDestroyed(new_node.id()));
            }
            return;
        }
        let node_id = new_node.id();
        // OPENAPP-PATCH-LAYOUT-CHANGED: a moved/resized node (scroll,
        // window reflow, animation) re-locates its AX frame; count it so
        // `into_result` batches ONE LayoutChanged for the update. Only
        // reached for filter == Include (the early-return above handles
        // excluded nodes).
        if old_node.bounding_box() != new_node.bounding_box() {
            self.moved += 1;
        }
        let old_wrapper = NodeWrapper(old_node);
        let new_wrapper = NodeWrapper(new_node);
        if old_wrapper.title() != new_wrapper.title() {
            self.events.push(QueuedEvent::Generic {
                node_id,
                notification: unsafe { NSAccessibilityTitleChangedNotification },
            });
        }
        let new_value = new_wrapper.value();
        if old_wrapper.value() != new_value {
            if !new_node.is_focused() && new_value.is_some_and(|v| matches!(v, Value::Bool(_))) {
                // Bool value changed event for the focused node must come last
                // in order for VoiceOver to announce it. Otherwise, if we raise
                // bool value changed events for other nodes after this one, VoiceOver
                // will announce them instead.
                self.events.insert(
                    0,
                    QueuedEvent::Generic {
                        node_id,
                        notification: unsafe { NSAccessibilityValueChangedNotification },
                    },
                );
            } else {
                self.events.push(QueuedEvent::Generic {
                    node_id,
                    notification: unsafe { NSAccessibilityValueChangedNotification },
                });
            }
        }
        if old_wrapper.supports_text_ranges()
            && new_wrapper.supports_text_ranges()
            && old_wrapper.raw_text_selection() != new_wrapper.raw_text_selection()
        {
            self.events.push(QueuedEvent::Generic {
                node_id,
                notification: unsafe { NSAccessibilitySelectedTextChangedNotification },
            });
        }
        if new_node.value().is_some()
            && new_node.live() != Live::Off
            && (new_node.value() != old_node.value()
                || new_node.live() != old_node.live()
                || old_filter_result != FilterResult::Include)
        {
            self.events
                .push(QueuedEvent::live_region_announcement(new_node));
        }
        if new_node.is_selected() != old_node.is_selected()
            || (old_filter_result != FilterResult::Include && new_node.is_selected() == Some(true))
        {
            self.enqueue_selected_rows_change_if_needed(new_node);
        }
    }

    fn focus_moved(&mut self, _old_node: Option<&Node>, new_node: Option<&Node>) {
        if let Some(new_node) = new_node {
            if filter(new_node) != FilterResult::Include {
                return;
            }
            self.events.push(focus_event(new_node.id()));
        }
    }

    fn node_removed(&mut self, node: &Node) {
        self.insert_text_change_if_needed(node);
        if let Some(true) = node.is_selected() {
            self.enqueue_selected_rows_change_if_needed(node);
        }
        self.events.push(QueuedEvent::NodeDestroyed(node.id()));
    }
}
