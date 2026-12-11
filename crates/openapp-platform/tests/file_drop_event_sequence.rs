//! **P4.6 PLAN §8.5 #14 conformance proof — platform-layer file-drop
//! event-sequence pinning.**
//!
//! This integration test exercises the OS-file-drop pipeline at the
//! [`crate::App`] dispatch boundary: every [`UiEvent::FileHovered`] /
//! [`UiEvent::FileHoveredCancelled`] / [`UiEvent::FileDrop`] payload
//! reaches an App's [`crate::App::on_event`] in the exact shape +
//! order the platform translation layer produces. The widget-level
//! dispatch arms in `openapp-widget`'s `Runtime::dispatch_event` are
//! tested separately in
//! `crates/openapp-widget/tests/misc_6/file_drop_dispatch.rs` (which can
//! reach `FileDropTarget` widgets, which `openapp-platform`'s test
//! crate cannot — `openapp-widget` depends on `openapp-platform`, so
//! a `dev-dependencies = { openapp-widget }` would close a build
//! cycle through `dev-dependencies`).
//!
//! # The three scenarios (PLAN §8.5 #14 sub-deliverable D)
//!
//! Per `docs/build/phase4/p4-6-file-drop-from-finder.md` § "Sub-
//! deliverable D":
//!
//! 1. **Hovered → Drop path.** A `FileHovered` payload is followed
//!    by a `FileDrop` payload. The App records the
//!    `(FileHovered, FileDrop)` sequence — the PLAN §8.5 #14
//!    state-machine integrity contract.
//! 2. **Hovered → HoveredCancelled path.** A `FileHovered` payload
//!    is followed by a `FileHoveredCancelled` payload. The App
//!    records the `(FileHovered, FileHoveredCancelled)` sequence —
//!    user dragged in then out without dropping.
//! 3. **Multi-path batch.** A `FileHovered` carrying 3 paths is
//!    followed by a `FileDrop` carrying 3 paths. The App asserts
//!    `paths.len() == 3` on both — pinning the platform-layer
//!    coalescing contract documented at
//!    `crates/openapp-platform/src/event_translate.rs:25-32` and
//!    inline-pinned at `event_translate.rs:tests::pending_drops_multi_path_batch_coalesces_into_single_emission`.
//!
//! # Test architecture
//!
//! Uses [`crate::headless::HeadlessHarness`] to drive a recording
//! `App` impl through the canonical `dispatch_event` path. The App
//! captures every `UiEvent` it receives; the test asserts on the
//! captured sequence.
//!
//! This shape mirrors the existing platform-layer integration tests
//! at `crates/openapp-platform/tests/seam_lifecycle_*.rs` — the
//! Headless harness is the canonical entry-point for cross-event
//! sequence assertions that don't need a real winit loop.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_paint::Painter;
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{App, EventResult, UiEvent, WindowId};

/// Recording App impl — captures every `UiEvent` delivered through
/// `on_event` so the test can assert on the sequence. Restricted to
/// the file-drop variants the test cares about (other events are
/// dropped to keep the comparator surface tight).
#[derive(Clone)]
struct RecorderApp {
    /// Shared interior-mutable Vec of recorded events. Cloned by the
    /// test harness so the original handle stays accessible after
    /// `HeadlessHarness::new` moves the app into the harness.
    events: Rc<RefCell<Vec<RecordedEvent>>>,
}

/// Discriminator + payload mirror for the file-drop variants. We
/// don't store the raw `UiEvent` because it doesn't `Clone`
/// trivially under the wire-format-stable contract (`UiEvent` is
/// `#[non_exhaustive]` and lacks `Clone`); a thin shadow type keeps
/// the assertion ergonomics local.
///
/// `#[allow(clippy::enum_variant_names)]` — every variant shares the
/// `File` prefix because the variants MIRROR the three file-drop
/// arms of `UiEvent` (`FileHovered` / `FileHoveredCancelled` /
/// `FileDrop`). The naming is load-bearing for the assertion
/// readability; removing the prefix would obscure the 1-to-1
/// shadow-type mapping the test relies on.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::enum_variant_names)]
enum RecordedEvent {
    FileHovered { paths: Vec<PathBuf>, pos: Point },
    FileHoveredCancelled,
    FileDrop { paths: Vec<PathBuf>, pos: Point },
}

impl RecorderApp {
    fn new() -> (Self, Rc<RefCell<Vec<RecordedEvent>>>) {
        let events = Rc::new(RefCell::new(Vec::new()));
        let app = Self {
            events: events.clone(),
        };
        (app, events)
    }
}

impl App for RecorderApp {
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        match event {
            UiEvent::FileHovered { paths, pos } => {
                self.events.borrow_mut().push(RecordedEvent::FileHovered {
                    paths: paths.clone(),
                    pos: *pos,
                });
            }
            UiEvent::FileHoveredCancelled => {
                self.events
                    .borrow_mut()
                    .push(RecordedEvent::FileHoveredCancelled);
            }
            UiEvent::FileDrop { paths, pos } => {
                self.events.borrow_mut().push(RecordedEvent::FileDrop {
                    paths: paths.clone(),
                    pos: *pos,
                });
            }
            _ => {}
        }
        EventResult::Ignored
    }

    fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {
        // No paint — the test asserts on event sequence only.
    }
}

/// Helper — single drop position for the canonical scenarios.
const DROP_POS: Point = Point::new(50.0, 50.0);

/// **PLAN §8.5 #14 scenario 1: Hovered → Drop path.**
///
/// User drags a file into the window (`FileHovered`), moves the
/// cursor (no UiEvent emitted directly; this just updates `last_pos`
/// in the translator — not modelled here because we drive at the
/// UiEvent level), then releases (`FileDrop`). The App receives
/// exactly two events in order: `FileHovered`, `FileDrop`.
// SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=App::on_event receives UiEvent::FileHovered then UiEvent::FileDrop in order with matching paths
#[test]
fn file_drop_event_sequence_hovered_then_drop() {
    let (app, events) = RecorderApp::new();
    let mut harness = HeadlessHarness::new(app, DEFAULT_SIZE);

    let path = PathBuf::from("/tmp/p4-6-scenario1.txt");

    // 1. Hover-enter.
    let _ = harness.dispatch_event(&UiEvent::FileHovered {
        paths: vec![path.clone()],
        pos: DROP_POS,
    });
    // 2. Drop.
    let _ = harness.dispatch_event(&UiEvent::FileDrop {
        paths: vec![path.clone()],
        pos: DROP_POS,
    });

    let recorded = events.borrow().clone();
    assert_eq!(
        recorded.len(),
        2,
        "scenario 1 should produce exactly 2 events (FileHovered, FileDrop); \
         got {recorded:?}"
    );
    match &recorded[0] {
        RecordedEvent::FileHovered { paths, pos } => {
            assert_eq!(paths, &vec![path.clone()]);
            assert_eq!(*pos, DROP_POS);
        }
        other => panic!("expected FileHovered first, got {other:?}"),
    }
    match &recorded[1] {
        RecordedEvent::FileDrop { paths, pos } => {
            assert_eq!(paths, &vec![path]);
            assert_eq!(*pos, DROP_POS);
        }
        other => panic!("expected FileDrop second, got {other:?}"),
    }
}

/// **PLAN §8.5 #14 scenario 2: Hovered → HoveredCancelled path.**
///
/// User drags a file into the window then drags back out without
/// releasing. The App receives `FileHovered`, `FileHoveredCancelled`
/// in order. No `FileDrop` is emitted.
// SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=App::on_event receives UiEvent::FileHovered then UiEvent::FileHoveredCancelled in order, no FileDrop
#[test]
fn file_drop_event_sequence_hovered_then_cancelled() {
    let (app, events) = RecorderApp::new();
    let mut harness = HeadlessHarness::new(app, DEFAULT_SIZE);

    let path = PathBuf::from("/tmp/p4-6-scenario2.txt");

    // 1. Hover-enter.
    let _ = harness.dispatch_event(&UiEvent::FileHovered {
        paths: vec![path.clone()],
        pos: DROP_POS,
    });
    // 2. Hover-cancel.
    let _ = harness.dispatch_event(&UiEvent::FileHoveredCancelled);

    let recorded = events.borrow().clone();
    assert_eq!(
        recorded.len(),
        2,
        "scenario 2 should produce exactly 2 events \
         (FileHovered, FileHoveredCancelled); got {recorded:?}"
    );
    match &recorded[0] {
        RecordedEvent::FileHovered { paths, .. } => {
            assert_eq!(paths, &vec![path]);
        }
        other => panic!("expected FileHovered first, got {other:?}"),
    }
    assert!(
        matches!(&recorded[1], RecordedEvent::FileHoveredCancelled),
        "expected FileHoveredCancelled second, got {:?}",
        &recorded[1]
    );
    // Negative witness — no FileDrop arrived.
    assert!(
        !recorded
            .iter()
            .any(|e| matches!(e, RecordedEvent::FileDrop { .. })),
        "scenario 2 must NOT emit a FileDrop (user dragged out without releasing); \
         got {recorded:?}"
    );
}

/// **PLAN §8.5 #14 scenario 3: Multi-path batch.**
///
/// User drags 3 files into the window, then drops all 3. The App
/// receives ONE `FileHovered` with `paths.len() == 3` followed by
/// ONE `FileDrop` with `paths.len() == 3` — the platform-layer
/// coalescing contract per `event_translate.rs:25-32`. The
/// translator-level coalescing is pinned at
/// `event_translate.rs::tests::pending_drops_multi_path_batch_coalesces_into_single_emission`;
/// this test pins the SHAPE of the resulting App-level event
/// stream (the translator produces these events; we assert the App
/// sees exactly the coalesced form).
// SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=App::on_event receives one FileHovered and one FileDrop, each carrying paths.len()==3 in arrival order
#[test]
fn file_drop_event_sequence_multi_path_batch() {
    let (app, events) = RecorderApp::new();
    let mut harness = HeadlessHarness::new(app, DEFAULT_SIZE);

    let p1 = PathBuf::from("/tmp/p4-6-multi-1.txt");
    let p2 = PathBuf::from("/tmp/p4-6-multi-2.txt");
    let p3 = PathBuf::from("/tmp/p4-6-multi-3.txt");
    let paths = vec![p1.clone(), p2.clone(), p3.clone()];

    // 1. Coalesced hover (3 paths in one event — the translator
    //    accumulates per-path winit `HoveredFile(path)` calls into
    //    a single UiEvent::FileHovered before emission).
    let _ = harness.dispatch_event(&UiEvent::FileHovered {
        paths: paths.clone(),
        pos: DROP_POS,
    });
    // 2. Coalesced drop (3 paths in one event).
    let _ = harness.dispatch_event(&UiEvent::FileDrop {
        paths: paths.clone(),
        pos: DROP_POS,
    });

    let recorded = events.borrow().clone();
    assert_eq!(
        recorded.len(),
        2,
        "scenario 3 should produce exactly 2 events (one FileHovered + one \
         FileDrop, each with paths.len()==3); got {recorded:?}"
    );
    match &recorded[0] {
        RecordedEvent::FileHovered {
            paths: got_paths, ..
        } => {
            assert_eq!(
                got_paths.len(),
                3,
                "scenario 3 FileHovered should carry exactly 3 paths (got {})",
                got_paths.len()
            );
            assert_eq!(got_paths[0], p1);
            assert_eq!(got_paths[1], p2);
            assert_eq!(got_paths[2], p3);
        }
        other => panic!("expected FileHovered first, got {other:?}"),
    }
    match &recorded[1] {
        RecordedEvent::FileDrop {
            paths: got_paths, ..
        } => {
            assert_eq!(
                got_paths.len(),
                3,
                "scenario 3 FileDrop should carry exactly 3 paths (got {})",
                got_paths.len()
            );
            assert_eq!(got_paths[0], p1);
            assert_eq!(got_paths[1], p2);
            assert_eq!(got_paths[2], p3);
        }
        other => panic!("expected FileDrop second, got {other:?}"),
    }
}
