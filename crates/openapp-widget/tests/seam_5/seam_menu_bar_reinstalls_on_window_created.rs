//! **Native-menu buildout seam — `App::window_created(MAIN, ..)` RE-INSTALLS
//! the stashed menu-bar def even though the MAIN runtime pre-exists.**
//!
//! # The defect this pins
//!
//! `WidgetApp::window_created` fans the `with_menu_bar`-stashed def back
//! into `set_menu_bar(id, def)` — but that block lived INSIDE the
//! `!runtime_was_present` gate, and the MAIN runtime is allocated EAGERLY
//! in `WidgetApp::new`, so for the MAIN window (`runtime_was_present ==
//! true`) the re-install NEVER ran. That silently worked for the default
//! in-canvas policy (the construction-time registry write survives app
//! launch) but broke `MenuPolicy::Native`: the construction-time
//! `NSApp.setMainMenu` install is CLOBBERED by winit's default menu during
//! launch, and with no post-launch re-install the native menu bar
//! silently reverted to winit's. The fix hoists the block out of the gate
//! (the same A1/ledger-#2 hoist the AccessKit adapter install needed).
//!
//! # The witness shape
//!
//! Policy-independent: it drives the DEFAULT (in-canvas registry) arm,
//! because the registry is observable headlessly while `NSApp.mainMenu`
//! needs the AppKit main thread. The mechanism pinned is the SAME line —
//! "window_created fires `set_menu_bar(MAIN, def)` at all":
//!
//! 1. `with_menu_bar(def)` — construction-time install (registry set).
//! 2. `registry::clear_all_for_test()` — simulate the install being lost
//!    (the headless stand-in for winit's launch-time clobber).
//! 3. `app.window_created(MAIN, ..)` — the production post-launch hook.
//! 4. Assert the registry holds the def again. Pre-hoist this is RED
//!    (the gated block never ran for MAIN); post-hoist GREEN.

#![forbid(unsafe_code)]

use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_platform_services::menu::registry;
use openapp_platform_services::MenuDef;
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=mechanism-witness; mechanism=window_created(MAIN) re-fires set_menu_bar for the eagerly-allocated MAIN runtime so a launch-time-clobbered menu install recovers
#[test]
fn window_created_reinstalls_menu_def_for_the_eager_main_runtime() {
    on_main(|| {
        // The registry is thread-local — this worker thread's view is
        // hermetic to this test binary.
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

        let mut app = WidgetApp::new(|| WidgetApp::root(InertBody))
            .with_menu_bar(MenuDef::new("File", Vec::new()));
        assert!(
            registry::get_menu_bar(WindowId::MAIN).is_some(),
            "precondition: with_menu_bar installs synchronously at construction"
        );

        // Simulate the construction-time install being LOST after
        // construction but before the window exists — headless stand-in
        // for winit's launch-time default-menu clobber of a pre-launch
        // NSApp.setMainMenu (the Native failure this seam guards).
        registry::clear_menu_bar(WindowId::MAIN);
        assert!(registry::get_menu_bar(WindowId::MAIN).is_none());

        // The production post-launch hook. MAIN's runtime was allocated
        // EAGERLY in WidgetApp::new, so runtime_was_present == true here —
        // exactly the arm the pre-hoist gate skipped.
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);

        assert!(
            registry::get_menu_bar(WindowId::MAIN).is_some(),
            "window_created(MAIN) must RE-INSTALL the stashed menu-bar def even though the \
             MAIN runtime pre-exists (runtime_was_present == true). If this is None, the \
             re-install block is gated on !runtime_was_present again — under \
             MenuPolicy::Native that regression hands the native menu bar back to \
             winit's launch-time default menu."
        );
    });
}
