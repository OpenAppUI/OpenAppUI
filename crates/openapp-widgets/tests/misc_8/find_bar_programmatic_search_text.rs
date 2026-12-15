//! Programmatic search-text drives the LIVE find — behavioral witness.
//!
//! Regression pin for the "invalid v0.2 deferral" ruling on carrier
//! `v0.2-find-bar-search-text`: `WindowHandle::find_bar().search_text_signal()`
//! hands out a `Signal<String>` whose writes were **disconnected from the
//! live search** in v0.1 (the write landed in a facade cell that drove
//! nothing; the mirrored "source" signal was `#[allow(dead_code)]` and
//! never written). A user writing `search_text_signal().set("foo")` reasonably
//! expects the find bar to search for "foo"; before the fix it did not.
//!
//! These witnesses assert the OBSERVABLE result of a programmatic
//! `search_text_signal().set(...)`: the LIVE find bar re-resolves its match set
//! against the focused TextField's real model. They use ONLY the stable
//! public handle (`search_text_signal()`), so an AP#18 revert of the wiring
//! makes them fail on the ASSERTION (match count stays 0), not on a
//! compile error.

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{FindBarController, Key, Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::Runtime;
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

/// Construct a fresh per-window [`Runtime`] containing one
/// [`TextField`] as the root. Returns the runtime + the field's arena id.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    // Install an en-US translator so the "No matches" counter resolves to
    // its English source (mirrors the sibling live-target harness).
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

/// A programmatic `search_text_signal().set(...)` on an ALREADY-surfaced bar
/// drives the live match set: setting "o" over "hello world" finds two.
#[test]
fn programmatic_search_text_set_drives_live_search() {
    on_main(|| {
        let window = wid(701);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // Surface the bar via the real Cmd+F path (isolates the SET path
        // from the auto-surface arm below).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_view().is_some(),
            "Cmd+F must surface a bar to program",
        );

        // Program the query through the PUBLIC reactive handle.
        let controller = FindBarController::for_window(window);
        controller.set_search_text("o".to_string());
        // Fire the facade→command reconcile effect (enqueues SetSearchText).
        SignalRuntime::flush();
        // Drain the queued command onto the live bar.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        let view = runtime.find_bar_view().expect("bar still surfaced");
        assert_eq!(
            view.match_count_for_test(),
            2,
            "programmatic search_text_signal().set(\"o\") must drive the LIVE search: \
             two 'o' in 'hello world'",
        );

        // The handle also reads back the programmed value.
        assert_eq!(
            controller.search_text_signal().get(),
            "o",
            "search_text_signal() reflects the programmatically-set query",
        );
    });
}

/// A programmatic set that CHANGES the query re-resolves the live match
/// set (not a one-shot latch): "o" (2) then "l" (3 in "hello world").
#[test]
fn programmatic_search_text_change_re_resolves_matches() {
    on_main(|| {
        let window = wid(702);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        let controller = FindBarController::for_window(window);

        controller.set_search_text("o".to_string());
        SignalRuntime::flush();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        assert_eq!(
            runtime.find_bar_view().expect("bar").match_count_for_test(),
            2,
            "first query 'o' finds two",
        );

        controller.set_search_text("l".to_string());
        SignalRuntime::flush();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        assert_eq!(
            runtime.find_bar_view().expect("bar").match_count_for_test(),
            3,
            "changed query 'l' re-resolves to three ('hello world')",
        );
    });
}

/// LIVE TYPING mirrors into the read handle: after real TextInput
/// keystrokes build the bar query, `search_text_signal().get()` observes the
/// typed query — the handle is a faithful mirror of the live query, not
/// only of programmatic sets.
#[test]
fn typing_mirrors_into_search_text_read() {
    on_main(|| {
        let window = wid(704);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // Cmd+F surfaces the bar AND auto-focuses its embedded search
        // field; the keystrokes below reach it through the focus-scoped
        // popup-body claim (NO set_search_query anywhere).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "o";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        assert_eq!(
            runtime.find_bar_view().expect("bar").current_search_query(),
            "o",
            "precondition: the typed keystroke built the live bar query",
        );

        let controller = FindBarController::for_window(window);
        SignalRuntime::flush();
        assert_eq!(
            controller.search_text_signal().get(),
            "o",
            "search_text_signal() must mirror the LIVE query built by real typing \
             — not only programmatic sets",
        );
    });
}

/// Dismissing the bar parks the read handle at `""` — the live query is
/// gone (blank-on-reopen per Pitfall 15), and the mirror stays faithful.
#[test]
fn dismiss_parks_search_text_read_at_empty() {
    on_main(|| {
        let window = wid(705);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "o";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        let controller = FindBarController::for_window(window);
        SignalRuntime::flush();
        assert_eq!(
            controller.search_text_signal().get(),
            "o",
            "precondition: typing mirrored into the read handle",
        );

        // Esc dismisses via the real dispatch path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_view().is_none(), "Esc dismissed the bar");
        SignalRuntime::flush();
        assert_eq!(
            controller.search_text_signal().get(),
            "",
            "after dismiss the live query is gone — the mirror parks at \"\"",
        );

        // And the parked mirror must NOT resurrect the bar (no stale
        // echo command re-surfacing after Esc).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        assert!(
            runtime.find_bar_view().is_none(),
            "the dismiss-park must not enqueue a command that re-surfaces \
             the bar",
        );
    });
}

/// A PENDING programmatic set (written but not yet reconciled — no flush
/// has run) must survive a live-query change that follows it: the
/// programmatic query must never be silently swallowed by the tail mirror
/// of the live query (the exact error-prone-design class this API was
/// rebuilt to eliminate).
///
/// Option D (main-green D1, ARCH §4.3 "Event boundary"): an event boundary
/// is a flush boundary when work is pending, so the keystroke that follows
/// the pending set FIRST reconciles it onto the live bar (the reconcile
/// effect runs in the boundary flush, the drained `SetSearchText` lands
/// before delivery) and THEN types into the reconciled query. The pending
/// window can no longer span a keystroke; the observable is therefore the
/// programmatic query WITH the keystroke appended — a swallowed set would
/// read as the live query grown from its old value instead.
#[test]
fn pending_programmatic_set_survives_tail_mirror() {
    on_main(|| {
        let window = wid(706);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // Live query "o" via real typing (tail-mirrored synchronously).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "o";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });

        let controller = FindBarController::for_window(window);
        // Programmatic set with NO flush yet (the pending window — e.g. a
        // handler's set during the frame)...
        controller.set_search_text("l".to_string());
        // ...and a real keystroke follows while the set is still pending. Its
        // event boundary reconciles "l" onto the bar first (option D), then
        // the keystroke grows the RECONCILED query: "lo". A mirror that
        // swallowed the pending set would leave the live query growing from
        // its old value instead ("oo").
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "o";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });

        // Drain.
        SignalRuntime::flush();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        assert_eq!(
            runtime.find_bar_view().expect("bar").current_search_query(),
            "lo",
            "the pending programmatic set must reach the live bar before the \
             next keystroke types into it — a swallowed set reads \"oo\"",
        );
        assert_eq!(
            runtime.find_bar_view().expect("bar").match_count_for_test(),
            1,
            "the query 'lo' re-resolved matches (1 in 'hello world')",
        );
        SignalRuntime::flush();
        assert_eq!(
            controller.search_text_signal().get(),
            "lo",
            "the read handle settles on the programmatic value with the \
             keystroke appended",
        );
    });
}

/// The mirror must be ECHO-FREE: idle events after typing must not
/// re-apply the query (a `SetSearchText` echo would call
/// `set_search_query`, which resets the current match index to 0).
#[test]
fn mirror_does_not_echo_reset_match_index() {
    on_main(|| {
        let window = wid(707);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "o";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        SignalRuntime::flush();

        // Advance to match index 1 — an echoed set_search_query("o") on a
        // later drain would reset this to 0.
        runtime.find_bar_view().expect("bar").find_next();
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar")
                .current_match_index_for_test(),
            Some(1),
            "precondition: advanced to the second match",
        );

        // Idle traffic: flush + dispatch, twice.
        SignalRuntime::flush();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        SignalRuntime::flush();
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
                .expect("bar")
                .current_match_index_for_test(),
            Some(1),
            "idle events must not echo a SetSearchText that resets the \
             current match index",
        );
    });
}

/// A programmatic set on a HIDDEN bar surfaces it and searches — the
/// friendly "find this" behavior (never a silent no-op).
#[test]
fn programmatic_search_text_from_hidden_surfaces_and_searches() {
    on_main(|| {
        let window = wid(703);
        let (mut runtime, id) = make_runtime_with_text_field(window, "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // No Cmd+F: the bar is NOT surfaced yet.
        assert!(
            runtime.find_bar_view().is_none(),
            "precondition: no bar before the programmatic set",
        );

        let controller = FindBarController::for_window(window);
        controller.set_search_text("o".to_string());
        SignalRuntime::flush();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        let view = runtime
            .find_bar_view()
            .expect("programmatic set surfaced the bar");
        assert_eq!(
            view.match_count_for_test(),
            2,
            "the auto-surfaced bar is pre-loaded with the programmed query",
        );
    });
}
