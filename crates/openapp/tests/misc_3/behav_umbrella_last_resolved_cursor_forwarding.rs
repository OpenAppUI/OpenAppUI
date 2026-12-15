//! **G89 behavioural witness — the UMBRELLA `openapp::WidgetApp` must forward
//! `App::last_resolved_cursor` to its inner `openapp_widget::WidgetApp`.**
//!
//! # The production bug this pins (and why the sibling gate is not enough)
//!
//! `openapp::WidgetApp` (`crates/openapp/src/widget_app.rs`) is a NEWTYPE that
//! WRAPS (does not re-export) `openapp_widget::WidgetApp` (`self.inner`) and
//! re-implements `openapp_platform::App` by forwarding each trait method. The
//! inner type overrides `last_resolved_cursor` (openapp-widget/src/app.rs) to
//! return the per-window runtime's deduped resolved-cursor cell (`§5.4` cursor
//! walk, CARD A9 / G87). The `App` trait DEFAULT
//! (`openapp-platform/src/app.rs`) returns `CursorIcon::Default`
//! UNCONDITIONALLY.
//!
//! If the umbrella does NOT explicitly forward `last_resolved_cursor`, the
//! always-`Default` trait default shadows the inner override for EVERY binary
//! built on `openapp::WidgetApp` — the exact G80 / `ax_hits` failure mode a
//! THIRD time. The failure is quiet: `HeadlessHarness::last_resolved_cursor()`
//! reads `CursorIcon::Default`, which VACUOUSLY satisfies any "cursor is
//! Default off the affordance" assertion, so the consumer kept a hand-rolled
//! `set_cursor_icon_request` recorder instead of reading the A9 seam.
//!
//! The mechanical completeness gate
//! (`sweep_r_widget_app_forwarding_gate`) pins the SOURCE surface (inner
//! override ⊆ umbrella forward). This witness pins the RUNTIME BEHAVIOUR
//! through the type production runs: a real hover over a widget whose
//! `Widget::cursor_icon` resolves a non-`Default` shape, read back through the
//! umbrella-level `App::last_resolved_cursor`.
//!
//! # The litmus (band-aid-immune / anti-false-green)
//!
//! Mentally revert the `fn last_resolved_cursor` arm of `impl App for
//! openapp::WidgetApp`. With it gone the trait DEFAULT runs and returns
//! `CursorIcon::Default` for every window — so the `IBeam` assertion below goes
//! RED. A `text_field`'s built-in `cursor_icon` returns `IBeam`
//! UNCONDITIONALLY over its body (`openapp-widgets/src/text_field.rs`), so the
//! resolved shape is a fixed non-`Default` invariant (not derived geometry).
//! The witness reads the production `App::last_resolved_cursor` decision on the
//! UMBRELLA type — the same call `HeadlessHarness::last_resolved_cursor` and
//! the platform pointer path make — so a getter/recorder band-aid cannot green
//! it.

#![forbid(unsafe_code)]

use openapp::{text_field, CursorIcon, EditHistory, WidgetApp};
use openapp_geo::{Point, Size};

// ── on_main singleton-worker serializer (verbatim house idiom). ─────────────
// `openapp-signals::SignalRuntime` asserts single-thread affinity (ARCH §4.3);
// cargo runs tests on many threads, so each body routes through one stable
// worker so `WidgetApp::new` (constructs a `SignalScope` transitively) + every
// signal touch land on one thread.

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// **G89 — hover over a `text_field` (IBeam) through the UMBRELLA harness; the
/// umbrella-level `App::last_resolved_cursor` MUST report the resolved shape.**
///
/// RED at HEAD: the umbrella does not forward `last_resolved_cursor`, so the
/// `App` trait default returns `CursorIcon::Default` regardless of the hover —
/// the assertion reads `Default` and fails. GREEN once the forward lands.
#[test]
fn umbrella_last_resolved_cursor_reports_the_hovered_widget_cursor() {
    on_main(|| {
        let builder = text_field(EditHistory::new(openapp::GapBuffer::from(
            "seed".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));

        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Seeded to Default before any MouseMove (the A9 cell's initial state).
        assert_eq!(
            h.last_resolved_cursor(),
            CursorIcon::Default,
            "[setup] the resolved-cursor cell must seed to Default before the first \
             MouseMove"
        );

        let field_id = handle.widget_id().expect("text_field minted a WidgetId");
        let rect = h
            .widget_bounds(field_id)
            .expect("[setup] the text_field must be laid out with committed bounds");
        let center = Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );

        // Production pointer path: a MouseMove over the field runs the §5.4
        // cursor-resolution walk, which resolves the field's unconditional IBeam
        // and stores it in the runtime's deduped resolved-cursor cell.
        let _ = h.mouse_move(center);

        let resolved = h.last_resolved_cursor();
        eprintln!(
            "WITNESS G89: hover text_field@{center:?} -> umbrella \
             last_resolved_cursor = {resolved:?}"
        );

        // THE FORWARDER PIN. The inner override returns IBeam; the `App` trait
        // default returns Default. Reading the UMBRELLA's decision proves it
        // routes to `self.inner` — revert the forward and the default's Default
        // makes this RED.
        assert_eq!(
            resolved,
            CursorIcon::IBeam,
            "G89 UMBRELLA FORWARDER BINDING: hovering a `text_field` (whose \
             `Widget::cursor_icon` resolves IBeam unconditionally) through the \
             umbrella `openapp::WidgetApp` must report IBeam via \
             `App::last_resolved_cursor`. Got {resolved:?} — the umbrella newtype \
             is not forwarding `last_resolved_cursor` to `self.inner`, so the \
             always-`Default` `App` trait default shadows the inner override (the \
             G80 / ax_hits class, a third time)."
        );
    });
}
