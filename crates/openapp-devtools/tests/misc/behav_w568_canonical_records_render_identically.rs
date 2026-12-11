//! **w5-68 — a DevTools render never pins ids, lines or timestamps.**
//!
//! The data-bearing DevTools goldens rendered the live ring, so every source
//! edit re-drew them: a `runtime.rs` edit moves the `file:line` a record
//! carries, one more span allocated earlier shifts every span id, the synthetic
//! clock shifts every timestamp. None of that is the pane's contract.
//!
//! The fixture ring ([`set_fixture_ring_for_test`]) renders a known record
//! list and re-numbers it at ring INGEST — the one point every pane reads
//! from — so a fixture list `L` and the same list `L'` with every span /
//! signal / widget id, source line, file and timestamp offset (what an
//! unrelated source edit does to a live trace) render the SAME pixels in every
//! workspace. Non-vacuity: the fixture visibly changes each workspace against
//! an empty ring, and the painted ring holds exactly the fixture (live records
//! — the inspector's own unattributed flushes included — stay out).

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::num::NonZeroU64;

use openapp_devtools::{
    current_subscriber_handle, current_subscriber_len, install_devtools_with, push_record_for_test,
    set_fixture_ring_for_test, DevToolsConfig, DevToolsRoot,
};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind, TraceRecord};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 1000.0,
    height: 650.0,
};

/// The DevTools window of this harness — never `MAIN`, so the runtime's
/// DevTools-window predicate keeps the inspector's own frames out of the ring.
const DEVTOOLS_RAW: u64 = 7;

fn devtools_window() -> WindowId {
    WindowId::from_raw(NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

fn mount() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
    openapp_text::install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(openapp_platform::WindowId::MAIN, devtools_window())
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(devtools_window(), || {
            WidgetApp::root(root)
        }));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// What an unrelated source edit does to a live trace: every id allocated
/// later, every line moved, the clock further along, another file path.
#[derive(Clone, Copy)]
struct Drift {
    span: u64,
    signal: u64,
    widget: u64,
    line: u64,
    time: u64,
    file: &'static str,
}

const AS_RECORDED: Drift = Drift {
    span: 0,
    signal: 4_294_967_296,
    widget: 0,
    line: 0,
    time: 500_000,
    file: "crates/openapp-widget/src/runtime.rs",
};

const AFTER_AN_EDIT: Drift = Drift {
    span: 1_000,
    signal: 4_294_967_296 + 77,
    widget: 33,
    line: 985,
    time: 623_456,
    file: "crates/openapp-widget/src/runtime/paint.rs",
};

fn span(d: Drift, n: u64) -> SpanId {
    // A live id is an allocation count; the ordinal constructor is the only
    // way a test names one.
    SpanId::__from_ordinal_for_test(NonZeroU64::new(d.span + n).expect("non-zero"))
}

#[allow(clippy::too_many_arguments)]
fn record(
    d: Drift,
    kind: TraceKind,
    id: Option<u64>,
    parent: Option<u64>,
    name: &str,
    at: u64,
    duration_ns: Option<u64>,
    fields: Vec<(&str, OwnedFieldValue)>,
) -> TraceRecord {
    TraceRecord::new(kind, name.to_string())
        .with_id(id.map(|n| span(d, n)))
        .with_parent(parent.map(|n| span(d, n)))
        .with_fields(
            fields
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
        .with_wall_time_ns(d.time + at)
        .with_duration_ns(duration_ns)
        .with_origin_window(openapp_trace::TraceOrigin::from_raw(1))
}

/// One frame that paints a widget after a signal write, then a click the
/// widget handles — the shapes the Event Log, Signals, Flame, Dirty-diff,
/// Repaint-chain and Hit-test panes each render.
fn fixture(d: Drift) -> Vec<TraceRecord> {
    use OwnedFieldValue::{Debug, Str, U64};
    use TraceKind::{Event, SpanEnter, SpanExit};
    let src = |line: u64| {
        vec![
            ("file", Str(d.file.to_string())),
            ("line", U64(d.line + line)),
        ]
    };
    let with = |mut base: Vec<(&'static str, OwnedFieldValue)>,
                more: Vec<(&'static str, OwnedFieldValue)>| {
        base.extend(more);
        base
    };
    vec![
        record(
            d,
            Event,
            None,
            None,
            "signal::set",
            0,
            None,
            with(
                src(120),
                vec![
                    ("signal", U64(d.signal + 1)),
                    ("prev", Debug("0".into())),
                    ("new", Debug("1".into())),
                ],
            ),
        ),
        record(d, SpanEnter, Some(1), None, "frame", 1_000, None, vec![]),
        record(
            d,
            SpanEnter,
            Some(2),
            Some(1),
            "layout::pass",
            2_000,
            None,
            vec![],
        ),
        record(
            d,
            SpanExit,
            Some(2),
            Some(1),
            "layout::pass",
            5_000,
            Some(3_000),
            vec![],
        ),
        record(
            d,
            SpanEnter,
            Some(3),
            Some(1),
            "widget::paint",
            6_000,
            None,
            vec![("widget", U64(d.widget + 5))],
        ),
        record(
            d,
            Event,
            None,
            Some(3),
            "runtime::mark_paint_dirty",
            6_500,
            None,
            with(
                src(64),
                vec![("widget", U64(d.widget + 5)), ("signal", U64(d.signal + 1))],
            ),
        ),
        record(
            d,
            SpanExit,
            Some(3),
            Some(1),
            "widget::paint",
            9_000,
            Some(3_000),
            vec![],
        ),
        record(
            d,
            SpanExit,
            Some(1),
            None,
            "frame",
            10_000,
            Some(9_000),
            vec![],
        ),
        record(
            d,
            Event,
            None,
            None,
            "runtime::dispatch_event",
            20_000,
            None,
            with(
                src(1_015),
                vec![
                    ("window_id", U64(1)),
                    ("event_kind", Str("mouse_down".into())),
                ],
            ),
        ),
        record(
            d,
            SpanEnter,
            Some(4),
            None,
            "widget::handle",
            20_500,
            None,
            vec![("widget", U64(d.widget + 5))],
        ),
        record(
            d,
            SpanExit,
            Some(4),
            None,
            "widget::handle",
            21_000,
            Some(500),
            vec![],
        ),
        record(
            d,
            Event,
            None,
            None,
            "event::dispatch.handled_by",
            21_500,
            None,
            with(src(422), vec![("handled_by", U64(d.span + 4))]),
        ),
    ]
}

fn clear_ring() {
    current_subscriber_handle()
        .expect("DevTools subscriber installed")
        .lock()
        .expect("DevTools subscriber mutex")
        .clear();
}

fn select_workspace(h: &mut HeadlessHarness<WidgetApp>, digit: &str) {
    let root = h
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime")
        .root()
        .expect("root mounted");
    h.app_mut()
        .runtime_mut(devtools_window())
        .expect("DevTools runtime")
        .set_focus(Some(root));
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character(digit.to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// Performance, Signals, Input — the three workspaces whose panes render
/// record data.
const WORKSPACES: [&str; 3] = ["1", "2", "3"];

/// Render every data workspace over exactly `records`, each on a full paint.
/// The workspace is selected FIRST, then the ring is reset (a `clear`
/// restarts the fixture's canonical numbering) and filled with the fixture, so
/// every workspace renders the same records from the same ordinals; the ring is
/// checked again after the paint.
fn render(h: &mut HeadlessHarness<WidgetApp>, records: &[TraceRecord]) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    for digit in WORKSPACES {
        select_workspace(h, digit);
        clear_ring();
        for r in records {
            push_record_for_test(r.clone());
        }
        h.app()
            .runtime(devtools_window())
            .expect("DevTools runtime")
            .arm_fault_force_full_clear();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            current_subscriber_len(),
            records.len(),
            "workspace Cmd+Alt+{digit}: the painted ring must hold exactly the fixture"
        );
        frames.push(h.framebuffer_rgba().to_vec());
    }
    frames
}

fn differing_pixels(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| p != q)
        .count()
}

// SEAM-TEST-TAXONOMY: kind=production-shape-pixel-witness; mechanism=ring_ingest_canonicalises_ids_lines_and_timestamps
#[test]
fn a_source_edit_does_not_redraw_a_devtools_render() {
    on_main(|| {
        let mut h = mount();
        set_fixture_ring_for_test(true);

        let empty = render(&mut h, &[]);
        let recorded = render(&mut h, &fixture(AS_RECORDED));
        let edited = render(&mut h, &fixture(AFTER_AN_EDIT));

        for (i, digit) in WORKSPACES.iter().enumerate() {
            let shown = differing_pixels(&empty[i], &recorded[i]);
            assert!(
                shown > 0,
                "premise: workspace Cmd+Alt+{digit} must render the fixture (identical to the \
                 empty ring)"
            );
            let drift = differing_pixels(&recorded[i], &edited[i]);
            assert_eq!(
                drift, 0,
                "workspace Cmd+Alt+{digit}: the same records after an unrelated source edit \
                 (ids, lines, file, timestamps offset) repainted {drift} pixel(s) — a DevTools \
                 render must not pin ids, lines or timestamps"
            );
        }
    });
}
