//! **P3.7.10 — FindBar × A11y Matrix-1 closure (T3).**
//!
//! Audit Matrix-1 cell `FindBar × A11y` was `✗` pre-Phase-3.7. The
//! P3.7.10 closure (per
//! `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//! §Cell sub-axis row 6) lifts it to `✓` via this witness.
//!
//! # The door (card `w5-160`)
//!
//! The bar opts into AT publishing through the one accessibility door,
//! `Accessible::accessibility_role` / `accessibility_label` on the built bar.
//! The declared name is folded into the PUBLISHED node by the runtime, so the
//! positive witness mounts the bar and reads the published tree.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `FindBar::accessibility`'s opt-in gate to always `None` → the
//! positive test finds no node; drop the query `value` → the value assertion
//! flips RED; drop the runtime's name fold → the name assertion flips RED.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{find_bar, Accessible, FindBar};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// phase6.7 (p6-7-20) — the find bar now embeds a real search `TextField`,
// so `find_bar().build()` mints that field's observation `Signal`s. The
// openapp-signals runtime is main-thread-pinned (ARCH §4.3 thread affinity);
// these two `#[test]` fns each run on a fresh cargo OS thread, so building the
// bar off the main thread trips the affinity assertion. Wrap both bodies in
// the `on_main()` singleton-worker serializer (the same harness-thread shim
// the sibling find-bar / i18n tests use) — assertions byte-unchanged, only the
// driving thread is serialized to main.

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=a mounted FindBar whose builder declared a role and a name (`Accessible`, w5-160) publishes { role: AxRole::Generic, name: the declared name, value: Some(query) } — per crates/openapp-widgets/src/find_bar.rs Widget::accessibility + the runtime's declared-name fold
#[test]
fn find_bar_publishes_accesskit_node_when_opted_in() {
    on_main(|| {
        // Mounted (w5-160): the bar's embedded search / replace fields register
        // real text models at insert, so the registry factory comes first.
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new(|| {
            let bar: FindBar = find_bar().query("hello").build();
            WidgetApp::root(
                bar.accessibility_role(AxRole::Generic)
                    .accessibility_label("Find toolbar"),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 480.0,
                height: 120.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let node = h
            .ax_walk()
            .into_iter()
            .map(|hit| hit.node)
            .find(|node| node.value.as_deref() == Some("hello"))
            .expect("the opted-in bar publishes a node carrying its query");
        assert_eq!(
            node.role,
            AxRole::Generic,
            "P3.7.10 — FindBar accessibility node must carry the declared \
             role. Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Find toolbar"),
            "P3.7.10 — FindBar accessibility node must carry the declared \
             name. Got name = {name:?}.",
            name = node.name,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=FindBar::accessibility() returns None when nothing was declared (opt-in negative — mirrors Button)
#[test]
fn find_bar_publishes_no_accesskit_node_when_not_opted_in() {
    on_main(|| {
        let bar: FindBar = find_bar().query("hello").build();
        let node = <FindBar as Widget>::accessibility(&bar);
        assert!(
            node.is_none(),
            "P3.7.10 — Default FindBar (no declared role or name) must \
             skip AT publishing per Button-mirror opt-in shape. \
             Got Some({:?}).",
            node,
        );
    });
}
