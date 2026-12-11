//! **HeadlessHarness AX-lookup end-to-end witnesses — resolve + click
//! controls by ACCESSIBILITY METADATA instead of pixel constants.**
//!
//! # The ergonomics gap this pins (CoWriter ship-gate dogfood, 2026-08-16)
//!
//! Every interactive consumer ship-gate (CoWriterOA
//! `tests/chat_reactive_shipgate.rs` et al.) hard-coded dump-derived pixel
//! constants (`CHAT_TAB: Point {x:170.0, y:124.0}`) because the harness
//! offered no label→widget resolution — so each intentional layout change
//! forced a constant-archaeology pass across every gate file. These
//! witnesses prove the replacement surface end-to-end over REAL widgets:
//!
//! 1. `find_by_label` + `click_hit` on a labeled button in the MAIN tree
//!    fires its action (no coordinates anywhere).
//! 2. The lookup sees the POPUP tree: a menu item inside an open
//!    `menu_button` dropdown is findable by label and clickable (popups are
//!    detached arena roots a naive root-walk would miss — the exact place
//!    hard-coded coordinates hurt most, because dropdown geometry moves
//!    with content).
//! 3. SYNTHETIC collection items are reachable: a `tab_panel` tab has NO
//!    `WidgetId` (it is a per-item AX node keyed `(owner, key)`), yet
//!    `find_by_role(Tab, Some(..))` resolves it and `click_hit` switches
//!    the selection — the literal `CHAT_TAB` shape.
//! 4. Not-found returns `None` (no panic), and two same-label controls are
//!    BOTH enumerable via `find_all_by_label` (the `find_by_*` ambiguity
//!    panic is pinned by the harness unit tests).
//! 5. A control named ONLY via the `labelled_by` relation
//!    (`labeled("Email", text_field(..))` — the form-row primitive) is
//!    findable by its ANNOUNCED name, mirroring what an AT reads out.

#![forbid(unsafe_code)]

use openapp::{
    button, column, labeled, menu_button, tab_panel, text, text_field, EditHistory, MenuDef,
    MenuItem, Signal, WidgetApp,
};
use openapp_a11y::AxRole;
use openapp_platform::headless::DEFAULT_SIZE;

use openapp_test_worker::on_main;

/// Witness 1 — find-and-click a labeled button in the MAIN tree: the
/// button's declared label resolves to a WIDGET-backed hit (composable with
/// the pre-existing `widget_id` surface), and clicking the hit fires the
/// button's action. Zero pixel constants.
#[test]
fn find_by_label_clicks_main_tree_button() {
    on_main(|| {
        let clicks: Signal<i32> = Signal::new(0);
        let clicks_body = clicks.clone();
        let app = WidgetApp::new(move || {
            let clicks = clicks_body.clone();
            WidgetApp::root(
                column()
                    .child(text("Toolbar"))
                    .child({
                        let __w = button("Accept All");
                        __w.clicked().listen({
                            let clicks = clicks.clone();
                            move |_| clicks.set(clicks.peek() + 1)
                        });
                        __w
                    })
                    .child(button("Discard")),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        h.tick();

        let hit = h
            .find(openapp_platform::query::Query::label("Accept All"))
            .unique_ax()
            .expect("the button's label is its published AX name");
        assert_eq!(hit.node.role, AxRole::Button);
        assert!(
            hit.widget_id().is_some(),
            "a button is a real arena widget — the hit must expose its WidgetId"
        );
        assert!(
            hit.bounds.is_some(),
            "a laid-out button must publish window-local bounds"
        );

        let _ = h.click_hit(&hit);
        assert_eq!(
            clicks.peek(),
            1,
            "clicking the found hit must fire the button action"
        );

        // The find-and-click one-liner drives the same resolution + click
        // path end-to-end.
        let _ = h.click_label("Accept All");
        assert_eq!(
            clicks.peek(),
            2,
            "click_label resolves the unique label and fires the action"
        );

        // Not-found arm: `None`, no panic — the test-author signal stays a
        // clean assertable value.
        assert!(h
            .find(openapp_platform::query::Query::label("No Such Control"))
            .unique_ax()
            .is_none());
    });
}

/// Witness 2 — the lookup SEES THE POPUP TREE: open a `menu_button`
/// dropdown by clicking its (label-resolved) trigger, then find the menu
/// item INSIDE the popup by label and click it. Dialog/dropdown geometry
/// moves with content — exactly where hard-coded coordinates rot fastest.
#[test]
fn find_by_label_reaches_menu_item_inside_open_popup() {
    on_main(|| {
        let accepted: Signal<bool> = Signal::new(false);
        let accepted_body = accepted.clone();
        let app = WidgetApp::new(move || {
            let accepted = accepted_body.clone();
            WidgetApp::root(column().child(menu_button(MenuDef::new(
                "Actions",
                vec![
                    {
        let __u48_label = "Accept Suggestion";
        let __u48_shortcut = None;
        let __u48_callback = {
                        let accepted = accepted.clone();
                        move || accepted.set(true)
                    };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp.tests.misc_4.behav_headless_ax_lookup.rs:124", __u48_sink)
    },
                    MenuItem::item("Reject Suggestion", None, "u48.fixture.crates.openapp.tests.misc_4.behav_headless_ax_lookup.rs:128", openapp_signals::Event::new()),
                ],
            ))))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        h.tick();

        // Before the popup opens the menu item is NOT published anywhere.
        assert!(h
            .find(openapp_platform::query::Query::label("Accept Suggestion"))
            .unique_ax()
            .is_none());

        let _ = h.click_label("Actions");
        assert!(
            h.has_open_popup(),
            "clicking the trigger must mount the dropdown popup"
        );

        // The popup subtree is a DETACHED arena root — the lookup must
        // enumerate it (main-tree-only coverage would return None here).
        let item = h
            .find(openapp_platform::query::Query::label("Accept Suggestion"))
            .unique_ax()
            .expect("open dropdown rows must be findable by label");
        let _ = h.click_hit(&item);
        assert!(
            accepted.peek(),
            "clicking the found menu row must fire its action"
        );
        assert!(
            !h.has_open_popup(),
            "the item click must also dismiss the dropdown"
        );
    });
}

/// Witness 3 — the `CHAT_TAB` shape: a `tab_panel` tab is a SYNTHETIC item
/// (no `WidgetId`), yet it is findable by role+label and clicking it
/// switches the bound selection signal.
#[test]
fn find_by_role_clicks_synthetic_tab_item() {
    on_main(|| {
        let selected: Signal<&'static str> = Signal::new("editor");
        let selected_body = selected.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                tab_panel(selected_body.clone())
                    .tab("editor", "Editor", text("editor body"))
                    .tab("chat", "Chat", text("chat body")),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        h.tick();

        let chat = h
            .find(openapp_platform::query::Query::role(
                AxRole::Tab,
                Some("Chat"),
            ))
            .unique_ax()
            .expect("tab headers publish synthetic Tab items with their label");
        assert_eq!(
            chat.widget_id(),
            None,
            "a tab is a synthetic per-item node, not an arena widget"
        );
        assert!(
            chat.bounds.is_some(),
            "on-bar tab headers publish their painted header rect"
        );

        let _ = h.click_hit(&chat);
        assert_eq!(
            selected.peek(),
            "chat",
            "clicking the found tab item must switch the selection"
        );
    });
}

/// Witness 4 — duplicate labels: both controls are enumerable via
/// `find_all_by_label`, in document order, each with its own identity. (The
/// `find_by_label` ambiguity PANIC contract is pinned at the harness unit
/// level — `harness_ax_lookup_duplicate_labels_panic_on_find_by`.)
#[test]
fn duplicate_labels_enumerable_via_find_all() {
    on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                column()
                    .child(button("OK"))
                    .child(text("middle"))
                    .child(button("OK")),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        h.tick();

        let all = h
            .find(openapp_platform::query::Query::label("OK"))
            .into_ax();
        assert_eq!(all.len(), 2, "both same-label buttons must be enumerated");
        assert_ne!(
            all[0].target, all[1].target,
            "the two hits carry distinct identities"
        );
        let (a, b) = (
            all[0].bounds.expect("laid out"),
            all[1].bounds.expect("laid out"),
        );
        assert!(
            a.origin.y < b.origin.y,
            "document order: the first declared button comes first"
        );
    });
}

/// Witness 5 — `labelled_by` resolution: `labeled("Email", text_field(..))`
/// names the field via the AX NODE RELATION (no copied string); the lookup
/// must announce the field under the label's text, mirroring what an AT
/// reads out.
#[test]
fn labelled_by_relation_resolves_announced_label() {
    on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(column().child(labeled(
                "Email",
                text_field(EditHistory::new(openapp::GapBuffer::new())).build(),
            )))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        h.tick();

        let field = h
            .find(openapp_platform::query::Query::role(
                AxRole::TextField,
                Some("Email"),
            ))
            .unique_ax()
            .expect("the labelled_by relation must resolve to the announced name");
        assert!(
            field.node.name.is_none(),
            "the field declares NO name of its own — the announced label \
             comes from the relation target (witness would silently weaken \
             if a future change copied the string into the node)"
        );
        assert!(field.widget_id().is_some());
    });
}
