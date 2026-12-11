//! No tick is consumed: the current bug is exposed without entering its endless walk.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_widgets::{column, container};
#[test]
#[should_panic(expected = "throwaway build arena")]
fn mount_refuses_children_owned_by_a_throwaway_build_arena_before_any_frame() {
    on_main(|| {
        let foreign = openapp_widget::build_arena::detached_build(|| column().child(container()));
        let _ = crate::common::mount(
            crate::common::MountSpec::new(Size {
                width: 100.0,
                height: 100.0,
            })
            .unpainted(),
            || foreign,
        );
    });
}
#[test]
#[should_panic(expected = "throwaway build arena")]
fn mount_refuses_a_foreign_child_even_when_its_raw_id_aliases_a_live_local_child() {
    on_main(|| {
        let foreign = openapp_widget::build_arena::detached_build(|| column().child(container()));
        let _ = crate::common::mount(
            crate::common::MountSpec::new(Size {
                width: 100.0,
                height: 100.0,
            })
            .unpainted(),
            || {
                let _live_local = openapp_widget::WidgetApp::root(container());
                foreign
            },
        );
    });
}
#[test]
fn pending_mode_values_still_mount_through_the_live_session() {
    on_main(|| {
        let pending = openapp_widget::build_arena::paint_build(|| column().child(container()));
        let mut h = crate::common::mount(
            crate::common::MountSpec::new(Size {
                width: 100.0,
                height: 100.0,
            })
            .unpainted(),
            || pending,
        );
        h.tick_until_idle();
        assert!(h.app().runtime(h.window_id()).unwrap().root().is_some());
    });
}

#[test]
fn runtime_funnel_refusal_names_the_widget_and_both_fixes_without_allocating() {
    on_main(|| {
        let foreign = openapp_widget::build_arena::detached_build(|| column().child(container()));
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.insert_dyn_scoped(Box::new(foreign))
        }));
        let error = result
            .err()
            .expect("the live Runtime funnel must refuse a throwaway child before any frame");
        let message = error
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| error.downcast_ref::<&str>().copied())
            .expect("diagnostic text");
        assert!(
            message.contains("throwaway build arena"),
            "the actual error must name its throwaway origin: {message}"
        );
        assert_names_only_public_doors(message);
        assert!(
            message.contains("Column"),
            "the refusal names the widget: {message}"
        );
        assert_eq!(
            runtime.arena().len(),
            0,
            "refusal allocates no receiving nodes"
        );
        let child = runtime.scope_run(|| openapp_widget::WidgetApp::root(container()));
        runtime.set_root(child.id());
        assert_eq!(
            runtime.arena().len(),
            1,
            "panic unwind restores the receiving build scope"
        );
    });
}

#[test]
#[should_panic(expected = "throwaway build arena")]
fn a_prebuilt_throwaway_child_cannot_become_a_widget_app_root() {
    on_main(|| {
        let foreign = openapp_widget::build_arena::detached_build(|| {
            openapp_widget::WidgetApp::root(column().child(container()))
        });
        let _ = openapp_widget::WidgetApp::new_once(|| foreign);
    });
}

/// The refusal text tells an app what it can call: the public build doors the
/// umbrella exports, never a framework-internal entry point.
fn assert_names_only_public_doors(message: &str) {
    for public in ["WidgetApp::new", "WidgetApp::build"] {
        assert!(
            message.contains(public),
            "the refusal must name the public door `{public}`: {message}"
        );
    }
    for internal in [
        "detached_build",
        "paint_build",
        "scope_run",
        "insert_dyn",
        "build_arena::",
        "Runtime::",
    ] {
        assert!(
            !message.contains(internal),
            "the refusal names the internal door `{internal}`: {message}"
        );
    }
}

#[test]
fn a_foreign_ambient_arena_refusal_names_only_public_doors() {
    on_main(|| {
        let foreign = std::rc::Rc::new(std::cell::RefCell::new(openapp_widget::WidgetArena::new()));
        let mut receiving = openapp_widget::WidgetArena::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            openapp_widget::build_arena::with_build_arena_scope(&foreign, || {
                receiving.insert_dyn(Box::new(container()))
            })
        }));
        let error = result
            .err()
            .expect("an insert under a different, borrowable ambient arena must be refused");
        let message = error
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| error.downcast_ref::<&str>().copied())
            .expect("diagnostic text");
        assert!(
            message.contains("Container"),
            "the refusal names the widget: {message}"
        );
        assert_names_only_public_doors(message);
    });
}
