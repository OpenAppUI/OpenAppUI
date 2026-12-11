//! **GAPS G14h (batch b4 — nav & structure) — `.accessibility_label` swept
//! across the navigation & structural container widgets.**
//!
//! G14/G14b gave the control family an `.accessibility_label(impl Into<String>)`
//! name override + a name-only opt-in. This file extends the SAME surface to the
//! nav/structure widgets so a caller can name (or re-name) a landmark/region for
//! assistive tech consistently:
//!
//!   - **opt-in landmarks/regions** (`.accessibility_label(name)` = the shorthand
//!     that publishes a named node with the widget's NATURAL role, no role
//!     argument needed; a plain widget with no a11y builder still publishes NO
//!     node — the v0.1 opt-in contract): `Toolbar` (→ `AxRole::Toolbar`),
//!     `Breadcrumb` (→ `AxRole::Navigation`), `Sidebar` (→ `AxRole::Generic`),
//!     `ScrollArea` (→ `AxRole::Generic`), `DockArea`/`DockPanel`
//!     (→ `AxRole::Generic`), `Divider` (→ `AxRole::Separator`, decorative — the
//!     shorthand exists for uniformity; a plain `divider()` stays opt-out).
//!   - **always-published, content-derived name** (override wins over the
//!     existing content name): `GroupBox` (name-from-title), `TabPanel`
//!     (name-from-active-tab-label — always a `TabList`).
//!
//! Band-aid-immune observable = the REAL `openapp_widget::AccessibilityNode`
//! returned by `Widget::accessibility()` (the method the framework's step-10
//! `publish_ax` invokes), NOT a proxy/trace/grep. Each widget's node is read via
//! the fully-qualified `<Widget>::accessibility(&w)` (the inherent 2-arg
//! `.accessibility(role, name)` builder shares the name, so the trait form is
//! required) inside `common::on_main` (the widgets touch the signals runtime).
//!
//! Authored RED-first (the builders are absent → the file fails to COMPILE with
//! `no method named accessibility_label` on each type). Greened by the G14h b4
//! wiring in the same change; lands GREEN-by-execution. AP#18 per widget: revert
//! its gate/name resolution → the override / opt-in `assert` fires RED.
//!
//! DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14h.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    container, divider, dock_area, dock_panel, group_box, scroll_area, sidebar, tab_panel, toolbar,
    Breadcrumb, Container, Divider, DockArea, DockLayout, DockPanel, GroupBox, ScrollArea, Sidebar,
    TabPanel, Toolbar,
};

// ── opt-in landmarks/regions: `.accessibility_label` publishes with the
//    widget's NATURAL role; a plain widget still publishes NO node ───────────

#[test]
fn toolbar_accessibility_label_publishes_named_landmark() {
    on_main(|| {
        let t: Toolbar = toolbar().accessibility_label("Main toolbar");
        let node = crate::common::published_root_node(|| t)
            .expect("a named Toolbar opts into publishing (natural AxRole::Toolbar)");
        assert_eq!(node.name.as_deref(), Some("Main toolbar"));
        assert_eq!(node.role, AxRole::Toolbar, "natural role is Toolbar");
        // opt-in contract preserved: a plain toolbar with no a11y builder → None.
        let plain: Toolbar = toolbar();
        assert!(
            <Toolbar as Widget>::accessibility(&plain).is_none(),
            "plain toolbar stays opt-out (publishes no node) — unchanged v0.1 contract"
        );
    });
}

#[test]
fn breadcrumb_accessibility_label_publishes_named_landmark() {
    on_main(|| {
        let path = Signal::new(vec!["Home".to_string(), "Docs".to_string()]);
        let bc: Breadcrumb<String> =
            Breadcrumb::new(path, |s: &String| s.clone()).accessibility_label("Breadcrumb");
        let node = crate::common::published_root_node(|| bc)
            .expect("a named Breadcrumb opts into publishing (natural AxRole::Navigation)");
        assert_eq!(node.name.as_deref(), Some("Breadcrumb"));
        assert_eq!(node.role, AxRole::Navigation, "natural role is Navigation");
        // opt-in contract preserved: a plain breadcrumb → None.
        let plain: Breadcrumb<String> =
            Breadcrumb::new(Signal::new(vec!["Home".to_string()]), |s: &String| {
                s.clone()
            });
        assert!(
            <Breadcrumb<String> as Widget>::accessibility(&plain).is_none(),
            "plain breadcrumb stays opt-out (publishes no node) — unchanged"
        );
    });
}

#[test]
fn sidebar_accessibility_label_publishes_named_region() {
    // w5-160 — declared names read from the published tree (mounted);
    // direct reads construct in their own `detached_build`.
    on_main(|| {
        let node = crate::common::published_root_node(|| {
            sidebar(container()).accessibility_label("Navigation")
        })
        .expect("a named Sidebar opts into publishing (natural AxRole::Generic)");
        assert_eq!(node.name.as_deref(), Some("Navigation"));
        assert_eq!(node.role, AxRole::Generic, "natural role is Generic");
        // opt-in contract preserved: a plain sidebar → None.
        let plain: Sidebar<Container> =
            openapp_widget::build_arena::detached_build(|| sidebar(container()));
        assert!(
            <Sidebar<Container> as Widget>::accessibility(&plain).is_none(),
            "plain sidebar stays opt-out (publishes no node) — unchanged"
        );
    });
}

#[test]
fn scroll_area_accessibility_label_publishes_named_region() {
    // w5-160 — declared names read from the published tree (mounted);
    // direct reads construct in their own `detached_build`.
    on_main(|| {
        let node = crate::common::published_root_node(|| {
            scroll_area(container()).accessibility_label("Log output")
        })
        .expect("a named ScrollArea opts into publishing (natural AxRole::Generic)");
        assert_eq!(node.name.as_deref(), Some("Log output"));
        assert_eq!(node.role, AxRole::Generic, "natural role is Generic");
        // opt-in contract preserved: a plain scroll_area → None.
        let plain: ScrollArea<Container> =
            openapp_widget::build_arena::detached_build(|| scroll_area(container()));
        assert!(
            <ScrollArea<Container> as Widget>::accessibility(&plain).is_none(),
            "plain scroll_area stays opt-out (publishes no node) — unchanged"
        );
    });
}

#[test]
fn dock_area_accessibility_label_publishes_named_region() {
    on_main(|| {
        let d: DockArea = dock_area(DockLayout::leaf(openapp_widgets::DockPanelId::named("1")))
            .accessibility_label("Workspace");
        let node = crate::common::published_root_node(|| d)
            .expect("a named DockArea opts into publishing (natural AxRole::Generic)");
        assert_eq!(node.name.as_deref(), Some("Workspace"));
        assert_eq!(node.role, AxRole::Generic, "natural role is Generic");
        // opt-in contract preserved: a plain dock_area → None.
        let plain: DockArea = dock_area(DockLayout::leaf(openapp_widgets::DockPanelId::named("1")));
        assert!(
            <DockArea as Widget>::accessibility(&plain).is_none(),
            "plain dock_area stays opt-out (publishes no node) — unchanged"
        );
    });
}

#[test]
fn dock_panel_accessibility_label_publishes_named_region() {
    // w5-160 — declared names read from the published tree (mounted);
    // direct reads construct in their own `detached_build`.
    on_main(|| {
        let node = crate::common::published_root_node(|| {
            dock_panel(openapp_widgets::DockPanelId::named("1"), container())
                .accessibility_label("Editor")
        })
        .expect("a named DockPanel opts into publishing (natural AxRole::Generic)");
        assert_eq!(node.name.as_deref(), Some("Editor"));
        assert_eq!(node.role, AxRole::Generic, "natural role is Generic");
        // opt-in contract preserved: a plain dock_panel → None.
        let plain: DockPanel = openapp_widget::build_arena::detached_build(|| {
            dock_panel(openapp_widgets::DockPanelId::named("2"), container())
        });
        assert!(
            <DockPanel as Widget>::accessibility(&plain).is_none(),
            "plain dock_panel stays opt-out (publishes no node) — unchanged"
        );
    });
}

#[test]
fn divider_accessibility_label_publishes_named_separator() {
    on_main(|| {
        // Divider is decorative by default; the shorthand exists for uniformity
        // and names a semantic separator when a caller opts in.
        let dv: Divider = divider().accessibility_label("Section break");
        let node = crate::common::published_root_node(|| dv)
            .expect("a named Divider opts into publishing (natural AxRole::Separator)");
        assert_eq!(node.name.as_deref(), Some("Section break"));
        assert_eq!(node.role, AxRole::Separator, "natural role is Separator");
        // decorative default preserved: a plain divider → None.
        let plain: Divider = divider();
        assert!(
            <Divider as Widget>::accessibility(&plain).is_none(),
            "plain divider stays decorative (publishes no node) — unchanged"
        );
    });
}

// ── always-published, content-derived name: override wins over the content ──

#[test]
fn group_box_accessibility_label_overrides_title() {
    on_main(|| {
        // Override wins — named independently of the title.
        let g: GroupBox = group_box("Network Settings").accessibility_label("Wireless");
        let node = crate::common::published_root_node(|| g)
            .expect("a named GroupBox opts into publishing (natural AxRole::Group)");
        assert_eq!(node.name.as_deref(), Some("Wireless"));
        assert_eq!(node.role, AxRole::Group, "natural role is Group");
        // no override, opted-in via role → the TITLE drives the name (unchanged).
        let titled: GroupBox = group_box("Network Settings").accessibility_role(AxRole::Generic);
        let tnode = crate::common::published_root_node(|| titled).expect("node");
        assert_eq!(
            tnode.name.as_deref(),
            Some("Network Settings"),
            "title fallback preserved"
        );
        // G14j name-from-content: a titled plain group_box names itself.
        let plain: GroupBox = group_box("Network Settings");
        let pnode = <GroupBox as Widget>::accessibility(&plain)
            .expect("a titled plain GroupBox default-publishes (name-from-content)");
        assert_eq!(pnode.name.as_deref(), Some("Network Settings"));
        assert_eq!(pnode.role, AxRole::Group, "natural role is Group");
        // truly-empty contract: empty title + no builder → None.
        let empty: GroupBox = group_box(String::new());
        assert!(
            <GroupBox as Widget>::accessibility(&empty).is_none(),
            "empty-title plain GroupBox (nothing to name) → None"
        );
    });
}

#[test]
fn tab_panel_accessibility_label_overrides_active_tab_label() {
    // w5-160 — declared names read from the published tree (mounted);
    // direct reads construct in their own `detached_build`.
    on_main(|| {
        // Override wins over the active tab's label; role stays TabList.
        let node = crate::common::published_root_node(|| {
            tab_panel(Signal::new(1_usize))
                .tab(0, "General", container())
                .tab(1, "Advanced", container())
                .accessibility_label("Settings sections")
        })
        .expect("TabPanel always publishes");
        assert_eq!(node.name.as_deref(), Some("Settings sections"));
        assert_eq!(node.role, AxRole::TabList, "role unchanged (TabList)");
        // no override → the container is unnamed (heat 1 / U6-4); the ACTIVE
        // tab item carries its label (selected == 1 → "Advanced").
        let plain: TabPanel<usize> = openapp_widget::build_arena::detached_build(|| {
            tab_panel(Signal::new(1_usize))
                .tab(0, "General", container())
                .tab(1, "Advanced", container())
        });
        let pnode =
            <TabPanel<usize> as Widget>::accessibility(&plain).expect("TabPanel always publishes");
        assert_eq!(
            pnode.name, None,
            "the NS-tier TabList container carries no content name (U6-4)"
        );
        assert_eq!(
            crate::common::selected_item_name(&plain).as_deref(),
            Some("Advanced"),
            "the active tab item carries the active tab's label"
        );
        assert_eq!(pnode.role, AxRole::TabList, "role unchanged (TabList)");
    });
}
