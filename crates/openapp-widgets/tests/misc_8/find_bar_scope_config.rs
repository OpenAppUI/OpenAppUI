//! App-facing ⌘F scope config round-trips to the live engine — behavioral
//! witness (findable-v2 Card C5).
//!
//! `FindBarController::set_scope(...)` / `scope().set(...)` hands the app a
//! way to configure the ⌘F search reach ([`FindScope`]) for a window. These
//! witnesses assert the OBSERVABLE result:
//!
//! - **drain round-trip** — a `set_scope` on an ALREADY-surfaced bar reaches
//!   the live engine after a flush + drain (the mounted bar's `find_scope`
//!   reflects it).
//! - **persistence across resurface** — a scope configured while NO bar is
//!   mounted persists on the durable platform facade, so the NEXT ⌘F surfaces
//!   a fresh bar already carrying it (a fresh bar is minted per ⌘F, so the
//!   engine must re-read the durable config on surface).
//! - **reactive read** — `scope().get()` reflects the configured value.
//!
//! They use ONLY the stable public handle (`FindBarController`), so an AP#18
//! revert of the drain-apply / surface-read wiring makes them fail on the
//! ASSERTION (scope stays `Page`), not on a compile error.

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{FindBarController, Key, Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::{FindScope, Runtime};
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] containing one [`TextField`] as
/// the root. Returns the runtime + the field's arena id.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 200.0,
        height: 30.0,
    });
    (runtime, id)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// A `set_scope` on an ALREADY-surfaced bar round-trips through the reconcile
/// + drain and reaches the live engine: the mounted bar's `find_scope`
/// flips from the default `Page` to the configured `FocusedTarget`.
#[test]
fn set_scope_round_trips_to_live_bar() {
    on_main(|| {
        let window = wid(721);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // Surface the bar via the real Cmd+F path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("Cmd+F surfaces a bar")
                .find_scope_for_test(),
            FindScope::Page,
            "precondition: a fresh bar defaults to Page scope",
        );

        // Configure the scope through the PUBLIC controller.
        let controller = FindBarController::for_window(window);
        controller.set_scope(FindScope::FocusedTarget);
        // Fire the facade→command reconcile effect (enqueues SetScope).
        SignalRuntime::flush();
        // Drain the queued command onto the live bar.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar still surfaced")
                .find_scope_for_test(),
            FindScope::FocusedTarget,
            "set_scope(FocusedTarget) must drive the LIVE engine scope",
        );
    });
}

/// A scope configured while NO bar is mounted persists on the durable facade,
/// so the NEXT ⌘F surfaces a fresh bar already carrying it — the fresh bar is
/// minted per ⌘F, so the engine re-reads the durable config on surface.
#[test]
fn scope_persists_across_resurface() {
    on_main(|| {
        let window = wid(722);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // No bar surfaced yet.
        assert!(
            runtime.find_bar_view().is_none(),
            "precondition: no bar before the scope config",
        );

        // Configure scope with no bar mounted.
        let controller = FindBarController::for_window(window);
        controller.set_scope(FindScope::FocusedTarget);
        SignalRuntime::flush();
        // Drain the SetScope command (no bar → nothing to apply live; the
        // durable facade holds the value).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        assert!(
            runtime.find_bar_view().is_none(),
            "configuring scope must NOT surface a bar (it is config, not \
             a find request)",
        );

        // Now the first ⌘F surfaces a fresh bar — it must carry the
        // pre-configured scope, not reset to Page.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("Cmd+F surfaced a bar")
                .find_scope_for_test(),
            FindScope::FocusedTarget,
            "a scope configured before the first ⌘F must apply to the \
             freshly-surfaced bar",
        );
    });
}

/// The reactive `scope()` read reflects a `set_scope` write (the two-way
/// accessor pair share one durable facade cell).
#[test]
fn scope_read_reflects_set_scope() {
    on_main(|| {
        let window = wid(723);
        let (_runtime, _id) = make_runtime_with_text_field(window, "hello world");

        let controller = FindBarController::for_window(window);
        assert_eq!(
            controller.scope_signal().get(),
            FindScope::Page,
            "the freshly-registered scope facade starts at the default Page",
        );

        controller.set_scope(FindScope::FocusedTarget);
        SignalRuntime::flush();
        assert_eq!(
            controller.scope_signal().get(),
            FindScope::FocusedTarget,
            "scope() reflects the programmatically-set scope",
        );
    });
}

/// Dismissing/re-surfacing keeps the durable scope config: after a Cmd+F →
/// Esc → Cmd+F cycle the second bar still honors a scope set before the
/// first surface (blank-query-on-reopen must NOT also reset scope).
#[test]
fn scope_survives_dismiss_resurface_cycle() {
    on_main(|| {
        let window = wid(724);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        let controller = FindBarController::for_window(window);
        controller.set_scope(FindScope::FocusedTarget);
        SignalRuntime::flush();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        // First surface honors it.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            runtime.find_bar_view().expect("bar").find_scope_for_test(),
            FindScope::FocusedTarget,
            "first surface honors the configured scope",
        );

        // Esc dismisses.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert!(runtime.find_bar_view().is_none(), "Esc dismissed the bar");

        // Second surface (fresh bar) still honors it.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            runtime.find_bar_view().expect("bar").find_scope_for_test(),
            FindScope::FocusedTarget,
            "the re-surfaced fresh bar still honors the durable scope config",
        );
    });
}
