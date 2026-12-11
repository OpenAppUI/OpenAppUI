//! **Behavioral trace witness — the `widget::register_children` span IS emitted
//! on a real mount.**
//!
//! Hook-removal (Option B) made `register_children` a first-class declarative
//! method the driver reads DIRECTLY off the concrete widget under a
//! `widget::register_children` trace span (the whole point of "hook removal":
//! the read is visible to the openapp-trace event log instead of being silently
//! forwarded through `impl Widget for Box<dyn Widget>`). The sibling
//! `spec_red_register_children_trace_span.rs` pins the span SOURCE-side (the
//! `span_enter!("widget::register_children", …)` literal in `arena.rs`). THIS
//! file is the stronger BEHAVIORAL proof: it installs a live trace subscriber,
//! mounts a real container through the production `WidgetApp::new` →
//! `WidgetArena::insert_dyn` driver, and asserts a `widget::register_children`
//! `SpanEnter` is actually RECORDED (carrying the `type_name` field the driver
//! passes). RED at base (the driver called the dunder BARE, no span); GREEN once
//! the driver emits the span.
//!
//! ## Why this is non-flaky (the two flake sources, each neutralized)
//!
//! 1. **Main-thread affinity.** `WidgetApp::new` constructs a `Runtime`
//!    (`SignalRuntime::assert_main_thread`), and `openapp-trace`'s
//!    `set_subscriber`/`clear_subscriber` carry their own same-thread-as-dispatch
//!    contract (see `InstalledTestSubscriber`'s Drop doc). EVERYTHING here —
//!    install, mount, read, AND the RAII guard's drop — runs on the single
//!    [`on_main`] worker thread, so both contracts hold. This is the same
//!    singleton-worker idiom the other reactive witnesses use.
//! 2. **Global-subscriber leakage / contention.** [`TestSubscriber::install`]
//!    returns an RAII guard that RESTORES the prior global slot on drop, so this
//!    test leaks no subscriber. And an integration-test file is its own binary
//!    (its own process), with a SINGLE `#[test]` fn here — so no sibling-in-
//!    process races on the global slot, under `cargo test` OR `nextest`.
//!
//! No subscriber polling, no sleeps, no absolute-ring fragility: the assertion is
//! a deterministic span COUNT after a synchronous mount.
//!
//! ## DO NOT WEAKEN
//!
//! Do not `#[ignore]`, invert, or relax the span-name match. `widget::register_children`
//! is the load-bearing DevTools/event-log vocabulary token (the sibling first-class
//! reads — `widget::register_text_model`, `widget::bind_widget_id`, … — share it).
//! AP#18: removing the driver's `span_enter!("widget::register_children", …)`
//! (arena.rs) must re-RED this.

#![forbid(unsafe_code)]

use openapp_platform::headless::DEFAULT_SIZE;
use openapp_trace::{TestSubscriber, TraceKind};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text};

// ── on_main single-worker serializer (task_7cb0d392 main-thread-affinity flake
//    guard). VERBATIM idiom from the sibling hook-removal certificate
//    (`'static` closures, no `unsafe`). The TestSubscriber guard's Drop runs at
//    the END of the on_main closure — i.e. ON the worker thread — satisfying the
//    openapp-trace set/clear_subscriber same-thread contract. ─────────────────

use openapp_widgets_testkit::on_main;

// ───────────────────────────────────────────────────────────────────────────
// Mounting a real container through the production driver records a
// `widget::register_children` SpanEnter (carrying the `type_name` field).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn mounting_a_container_emits_widget_register_children_span() {
    let (count, has_typed_field) = on_main(|| {
        // Install the recording subscriber. The RAII guard restores the prior
        // global slot when it drops at the end of THIS closure (worker thread).
        let guard = TestSubscriber::install();

        // Mount a real container through the PRODUCTION mount path:
        // `WidgetApp::new` -> `WidgetArena::insert_dyn` -> the first-class
        // `register_children` read wrapped in `widget::register_children`
        // (arena.rs). The column + its two text children each traverse
        // `insert_dyn`, so the span fires for each.
        let body = || WidgetApp::root(column().child(text("a")).child(text("b")));
        let app = WidgetApp::new(body);
        let _harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Read the captured records BEFORE the guard drops.
        let count = guard
            .subscriber()
            .count_spans_named("widget::register_children");
        let has_typed_field = guard.subscriber().records().iter().any(|r| {
            r.kind == TraceKind::SpanEnter
                && r.name == "widget::register_children"
                && r.fields.iter().any(|(k, _)| k == "type_name")
        });
        (count, has_typed_field)
        // `guard` drops here (worker thread) -> prior subscriber restored.
    });

    assert!(
        count >= 1,
        "mounting a container through the production `WidgetApp::new` driver must \
         record at least one `widget::register_children` SpanEnter — the \
         first-class insert-time read runs under its trace span (arena.rs). \
         Recorded {count}. A zero count means the driver did not emit the span \
         (e.g. it still calls the method bare, pre-hook-removal)."
    );
    assert!(
        has_typed_field,
        "the `widget::register_children` span must carry the `type_name` field \
         the driver passes (`(*child).type_name()`), mirroring the \
         `widget::register_text_model` span. No span carried a `type_name` field."
    );
}
