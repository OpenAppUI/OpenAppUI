//! **Native-menu buildout seam — `WidgetApp::with_native_menu_bar` commits
//! the process-global `MenuPolicy::Native` and bypasses the in-canvas
//! registry.**
//!
//! The builder is one-call ergonomics over "set the policy, then install
//! the def". Two observables pin it (the policy cell's getter is
//! crate-private by design):
//!
//! 1. **Policy committed:** the cell is write-once, so a subsequent
//!    `set_menu_policy(Drawn)` must now ERROR with
//!    `MenuPolicyConflict` — it can only do that if the builder
//!    committed `Native`.
//! 2. **No in-canvas strip:** under `Native`, `set_menu_bar` routes to
//!    the NSMenu backend instead of the per-window registry, so the
//!    registry stays EMPTY — the window keeps its full height (no 28px
//!    strip). (On this non-main test thread the NSMenu install itself
//!    fails `MainThreadMarker::new()` and is traced-and-degraded; the
//!    registry observation is unaffected.)
//!
//! Lives in its OWN test binary: the policy cell is process-global and
//! write-once, so sharing a binary with any other menu-policy test would
//! race the cell. `reset_menu_policy_for_test` restores the default for
//! hygiene at both ends.

#![forbid(unsafe_code)]

use openapp_platform::{MenuPolicy, WindowId};
use openapp_platform_services::menu::registry;
use openapp_platform_services::{set_menu_policy, MenuDef};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (signal thread-affinity) ──────────────

use openapp_test_worker::on_main;

struct InertBody;

impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=mechanism-witness; mechanism=with_native_menu_bar commits the write-once Native policy and routes the install away from the in-canvas registry
#[test]
fn with_native_menu_bar_commits_appglobal_and_skips_the_registry() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };

        // The menu model first, then the one presentation builder.
        let _app = WidgetApp::new(|| WidgetApp::root(InertBody))
            .with_menu_bar(MenuDef::new("File", Vec::new()))
            .menu_bar_presentation(openapp_widget::MenuBarPresentation::Native);

        // Observable 2 — on macOS the in-canvas registry stays EMPTY: the
        // native NSMenu replaces the 28px strip, it does not coexist with it.
        // Off macOS there is no native app-global bar yet, so `set_menu_bar`
        // under Native DEGRADES to the drawn bar (Windows-port svc-06,
        // `openapp_platform_services::set_menu_bar`): the registry holds the
        // def exactly as under Drawn, and the app keeps its menus.
        let registered = registry::get_menu_bar(WindowId::MAIN);
        if cfg!(target_os = "macos") {
            assert!(
                registered.is_none(),
                "with_native_menu_bar must NOT populate the in-canvas registry on macOS — \
                 the native menu replaces the strip, it does not coexist with it"
            );
        } else {
            assert!(
                registered.is_some(),
                "off macOS with_native_menu_bar must degrade to the drawn in-canvas bar \
                 (svc-06): the registry must hold the def, not drop the menus"
            );
        }

        // Observable 1 — the write-once policy cell now holds Native:
        // a conflicting set_menu_policy call must error.
        match set_menu_policy(MenuPolicy::Drawn) {
            Err(openapp_platform_services::MenuPolicyConflict { .. }) => {}
            other => panic!(
                "the policy cell must already be committed to Native after \
                 with_native_menu_bar, so set_menu_policy(Drawn) must return \
                 MenuPolicyConflict; got {other:?}"
            ),
        }
        // And re-committing the SAME policy is Ok (write-once semantics,
        // not poisoned state).
        assert!(set_menu_policy(MenuPolicy::Native).is_ok());

        drop(_app);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
    });
}
