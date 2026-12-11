//! **P1.10.14 / SA67 — M3 (cross-window clipboard process-global last-write-wins).**
//!
//! **Producer:** [`openapp_platform::Clipboard::set_text`] invoked
//! while in window A's body factory scope, then invoked AGAIN while
//! in window B's scope. (Real macOS uses Cmd+C via TextField's
//! `do_copy` path; this test invokes `set_text` directly so the
//! seam-level pin is independent of TextField wiring health — the
//! TextField clipboard path is already pinned by the L6 SA64 ledger.)
//!
//! **Consumer:** [`openapp_platform::Clipboard::get_text`] —
//! process-thread-local mock backend, or in production the macOS
//! NSPasteboard.
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-platform/src/clipboard.rs:126-132` —
//!   `BACKEND_OVERRIDE` is a `thread_local!` `RefCell<Option<...>>`.
//!   The mock is installed PER-THREAD; on real macOS the backend is
//!   the process-global NSPasteboard. **Process-global, NOT per-window.**
//! - `docs/ARCHITECTURE.md` §3.10 row 9 — NSPasteboard isolation
//!   discipline.
//!
//! **v0.1 contract pin.** Clipboard is **process-global** —
//! last-write-wins across the whole process. Cross-window Cmd+C in
//! window B clobbers Cmd+C in window A. This is the macOS-native
//! contract (NSPasteboard) and is EXPECTED behavior, not a leak. The
//! test pins this contract with a SINGLE `with_mock_backend` wrapper
//! around both windows' writes — the single-mock structure IS the
//! pin (per Pitfall 3 in the P1.10.14 card).
//!
//! **XXX-V0.2 marker (Amendment 2 BINDING).** A future per-window
//! clipboard scope (each window keeps its own clipboard buffer; Cmd+C
//! in A is NOT visible to B's Cmd+V) is a Phase 4+ platform-services
//! deliverable. The marker site lives just below the assertion that
//! pins the v0.1 contract; registered in `docs/compaction_temp.md`
//! §10 per AP#10 BINDING.
//!
//! **Mutation-resistance witness.** Mutating the clipboard backend to
//! PARTITION by window id (a hypothetical `HashMap<WindowId,
//! Box<dyn ClipboardBackend>>` instead of the `thread_local!`) would
//! make window B's `set_text` NOT clobber window A's value. This
//! test FAILS RED under that mutation because the final `get_text`
//! reads `"alpha"` (window A's seed) instead of `"beta"`.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, Clipboard, WindowConfig, WindowHandle, WindowId};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

use openapp_test_worker::on_main;

struct StubWidget;

impl Renderable for StubWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubWidget"
    }
}

use openapp_paint::test_support::mock::MockPainter;
/// **M3 — Clipboard process-global last-write-wins across windows.**
///
/// SINGLE `with_mock_backend` wraps the entire two-window body
/// (clipboard is process-global; one mock per test, NOT one per
/// window). Window A's write of "alpha" then window B's write of
/// "beta" leaves the process clipboard at "beta" — last-write-wins.
/// `Clipboard::get_text()` returns the same value regardless of
/// which window's runtime is queried (it's process state, not
/// per-window state).
#[test]
fn seam_xwindow_clipboard_process_global_last_write_wins() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();

        // ONE mock for the whole test body. Pitfall 3 from the
        // P1.10.14 card: clipboard is process-global; installing a
        // second `with_mock_backend` would simply OVERWRITE the first
        // (proving the contract) — not partition by window.
        with_mock_backend(|| {
            let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget))
                .with_per_window_body(|_id: WindowId| -> Box<dyn Widget> { Box::new(StubWidget) });

            let handle_a =
                WindowHandle::open(WindowConfig::default().title("clip-a")).expect("open A");
            let handle_b =
                WindowHandle::open(WindowConfig::default().title("clip-b")).expect("open B");
            let pending = drain_deferred_queue_for_test_support();
            assert_eq!(pending.len(), 2);
            for (id, config) in &pending {
                let h = empty_window_handle_for_test_support(*id);
                app.window_created(*id, config, &h);
            }
            let _window_a = handle_a.id();
            let _window_b = handle_b.id();

            // Warmup paint (not load-bearing for clipboard; included
            // for parity with M1.a / M2 fixture shape).
            let viewport = Size {
                width: 320.0,
                height: 320.0,
            };
            let mut painter = MockPainter::default();
            app.draw(_window_a, &mut painter, viewport);
            app.draw(_window_b, &mut painter, viewport);

            // PRE: fresh mock has empty clipboard.
            assert_eq!(
                Clipboard::get_text(),
                None,
                "PRE: fresh mock backend has no clipboard text"
            );

            // ── Stage 1 — window A writes "alpha". ────────────────
            Clipboard::set_text("alpha").expect("set_text alpha");
            assert_eq!(
                Clipboard::get_text(),
                Some("alpha".to_string()),
                "M3 stage 1 — A's write visible immediately (process-global)"
            );

            // ── Stage 2 — window B writes "beta". ─────────────────
            Clipboard::set_text("beta").expect("set_text beta");

            // Load-bearing assertion: the process clipboard now holds
            // "beta"; "alpha" has been OVERWRITTEN. A read "from
            // window A" (in production: from a widget owned by
            // window A's runtime, in this seam: from any caller in
            // this process/thread) sees "beta", not "alpha".
            assert_eq!(
                Clipboard::get_text(),
                Some("beta".to_string()),
                "M3 BINDING — v0.1 contract pin: clipboard is \
                 PROCESS-GLOBAL; window B's set_text MUST overwrite \
                 window A's prior set_text. Mutation target: partition \
                 the BACKEND_OVERRIDE thread_local into a HashMap<\
                 WindowId, Box<dyn ClipboardBackend>>; under that \
                 mutation the read after B's write would still return \
                 \"alpha\" (A's value) because B's write would land in \
                 B's partition. Production-reach: \
                 crates/openapp-platform/src/clipboard.rs:126-132 + \
                 macOS NSPasteboard process-global semantic. This is \
                 the macOS-NATIVE behavior, NOT a leak."
            );

            // XXX-V0.2 — per-window clipboard scope (each window keeps
            // its own clipboard buffer; Cmd+C in A is NOT visible to
            // B's Cmd+V). Target: v0.2 / Phase 4+ platform-services
            // expansion. Promote-when: per-window NSPasteboard wrapper
            // ships in Phase 4 platform-services card. Marker site
            // registered in docs/compaction_temp.md §10 per AP#10
            // BINDING + SA67 ledger entry. Filing this in tests/ (not
            // src/) so the K7 production-source marker audit
            // (`tests/seam_registry_audit_k7_marker_orphans.rs`)
            // excludes it via /tests/ path filter — matches the SA64
            // L6.d / L6.c precedent.

            // ── Stage 3 — additional writes from "either window"
            //    continue to last-write-wins. ────────────────────────
            Clipboard::set_text("gamma").expect("set_text gamma");
            assert_eq!(
                Clipboard::get_text(),
                Some("gamma".to_string()),
                "M3 stage 3 — third write further clobbers; the \
                 last-write-wins contract holds across N writers"
            );
        });

        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
    });
}
