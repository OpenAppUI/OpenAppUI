//! **OS file drops through the one drop door — runtime conformance proof.**
//!
//! Drives `Runtime::dispatch_event` with the three file-drop payloads
//! (`FileHovered` / `FileHoveredCancelled` / `FileDrop`) against a root widget
//! that declares `DropDecl<DroppedFiles>` (U5-10). The recorded declaration
//! callbacks are the assertion target:
//!
//! 1. **Hovered → Drop.** `on_enter` with the hovered paths, then the
//!    balancing `on_leave`, then exactly one commit carrying the dropped paths
//!    and the drop position (the walk re-resolves at the drop point).
//! 2. **Hovered → HoveredCancelled.** `on_enter`, then `on_leave`; no commit.
//! 3. **Refusal.** A `resolve` returning `None` refuses the payload: the hover
//!    and the drop report `Ignored` and fire nothing.
//!
//! The platform-layer event sequence is pinned by
//! `crates/openapp-platform/tests/file_drop_event_sequence.rs`.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{
    DropDecl, DropPlacement, DroppedFiles, MountCtx, PaintCtx, Renderable, Runtime, Widget,
};

use openapp_test_worker::on_main;

// ─── Recording DropDecl<DroppedFiles> widget. ──────────────────────────────

/// Recorded declaration callback.
#[derive(Debug, Clone, PartialEq)]
enum DropCall {
    Enter { paths: Vec<PathBuf> },
    Leave,
    // The target-local commit point; the zone sits at the window origin.
    Commit { paths: Vec<PathBuf>, at: (f32, f32) },
}

/// Fills the arena root (layout reports `c.max`) so any position inside the
/// viewport resolves to it; `accept` is the `resolve` verdict.
struct FileDropZone {
    log: Rc<RefCell<Vec<DropCall>>>,
    accept: Rc<Cell<bool>>,
}

impl Renderable for FileDropZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FileDropZone {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FileDropZone"
    }

    fn mount(&self, mount: &MountCtx<'_>) {
        mount.drag_source(
            openapp_widget::DragSourceDecl::new(|_| 1u8)
                .operations(openapp_widget::DragOperations::COPY),
        );
        let (enter, leave, commit) = (self.log.clone(), self.log.clone(), self.log.clone());
        let accept = self.accept.clone();
        mount.drop_target(
            DropDecl::new(move |files: DroppedFiles, pos| {
                commit.borrow_mut().push(DropCall::Commit {
                    paths: files.paths,
                    at: (pos.x, pos.y),
                })
            })
            .resolve(move |_: &DroppedFiles, _| accept.get().then_some(DropPlacement::Accept))
            .enter_probe_for_test(move |files: &DroppedFiles| {
                enter.borrow_mut().push(DropCall::Enter {
                    paths: files.paths.clone(),
                })
            })
            .leave_probe_for_test(move || leave.borrow_mut().push(DropCall::Leave)),
        );
    }
}

// ─── MockPainter — local test painter that satisfies the trait. ────────────

use openapp_paint::test_support::mock::MockPainter;
/// A runtime whose root `FileDropZone` fills the 200x200 viewport.
fn build_runtime_with_drop_zone(accept: bool) -> (Runtime, Rc<RefCell<Vec<DropCall>>>) {
    let log: Rc<RefCell<Vec<DropCall>>> = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let zone = FileDropZone {
        log: log.clone(),
        accept: Rc::new(Cell::new(accept)),
    };
    let (id, _h) = runtime.arena_mut().insert(Box::new(zone));
    runtime.set_root(id);
    // Initial tick so bounds populate (the drop walk hit-tests like MouseDown).
    let mut painter = MockPainter::default();
    runtime.tick(
        &[],
        Size {
            width: 200.0,
            height: 200.0,
        },
        &mut painter,
    );
    (runtime, log)
}

const HOVER_POS: Point = Point::new(50.0, 50.0);
const DROP_POS: Point = Point::new(80.0, 80.0);

/// **Scenario 1: Hovered → Drop.**
// SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=Runtime FileHovered arms the DroppedFiles carrier and enters the DropDecl; FileDrop leaves then commits once at the drop point
#[test]
fn file_drop_dispatch_hovered_then_drop_enters_leaves_and_commits_once() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, log) = build_runtime_with_drop_zone(true);
            let path = PathBuf::from("/tmp/p4-6-widget-1.txt");

            let r1 = runtime.dispatch_event(&UiEvent::FileHovered {
                paths: vec![path.clone()],
                pos: HOVER_POS,
            });
            assert_eq!(
                r1,
                EventResult::Handled,
                "an accepted file hover enters the zone"
            );
            assert_eq!(
                *log.borrow(),
                vec![DropCall::Enter {
                    paths: vec![path.clone()]
                }]
            );

            // The cursor moved between hover and release: the walk re-resolves.
            let r2 = runtime.dispatch_event(&UiEvent::FileDrop {
                paths: vec![path.clone()],
                pos: DROP_POS,
            });
            assert_eq!(r2, EventResult::Handled);
            assert_eq!(
                *log.borrow(),
                vec![
                    DropCall::Enter {
                        paths: vec![path.clone()]
                    },
                    DropCall::Leave,
                    DropCall::Commit {
                        paths: vec![path],
                        at: (DROP_POS.x, DROP_POS.y)
                    },
                ],
                "the drop balances the enter with one leave, then commits once"
            );
        });
    });
}

/// **Scenario 2: Hovered → HoveredCancelled.**
// SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=Runtime FileHoveredCancelled is the terminal clear_drag_hover: one balancing leave, no commit
#[test]
fn file_drop_dispatch_hovered_then_cancelled_leaves_without_commit() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, log) = build_runtime_with_drop_zone(true);
            let path = PathBuf::from("/tmp/p4-6-widget-2.txt");

            let r1 = runtime.dispatch_event(&UiEvent::FileHovered {
                paths: vec![path.clone()],
                pos: HOVER_POS,
            });
            assert_eq!(r1, EventResult::Handled);
            let r2 = runtime.dispatch_event(&UiEvent::FileHoveredCancelled);
            assert_eq!(r2, EventResult::Handled, "the cancel ends an entered hover");
            assert_eq!(
                *log.borrow(),
                vec![DropCall::Enter { paths: vec![path] }, DropCall::Leave]
            );

            // A second cancel has no hover to end.
            assert_eq!(
                runtime.dispatch_event(&UiEvent::FileHoveredCancelled),
                EventResult::Ignored
            );
            assert_eq!(log.borrow().len(), 2, "a stray cancel fires nothing");
        });
    });
}

/// **Scenario 3: a `resolve` refusal fires nothing.**
// SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=a DropDecl resolve returning None refuses the DroppedFiles payload: hover and drop are Ignored with no enter, leave or commit
#[test]
fn file_drop_dispatch_refusing_resolve_yields_ignored_and_no_callbacks() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, log) = build_runtime_with_drop_zone(false);
            let path = PathBuf::from("/tmp/p4-6-widget-refuse.txt");

            let r1 = runtime.dispatch_event(&UiEvent::FileHovered {
                paths: vec![path.clone()],
                pos: HOVER_POS,
            });
            assert_eq!(r1, EventResult::Ignored, "a refused hover enters nothing");
            let r2 = runtime.dispatch_event(&UiEvent::FileDrop {
                paths: vec![path],
                pos: DROP_POS,
            });
            assert_eq!(r2, EventResult::Ignored, "a refused drop commits nothing");
            assert!(
                log.borrow().is_empty(),
                "no callback fires for a refused payload: {:?}",
                log.borrow()
            );
        });
    });
}

#[test]
fn native_drop_without_hover_does_not_inherit_a_previous_typed_offer() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, log) = build_runtime_with_drop_zone(true);
            runtime.dispatch_drag_event(openapp_widget::DragEvent::Start {
                source_id: runtime.root().unwrap(),
                payload: 1u8,
                cursor: HOVER_POS,
            });
            runtime.dispatch_drag_event::<u8>(openapp_widget::DragEvent::Cancel);
            assert_eq!(
                runtime.dispatch_event(&UiEvent::FileDrop {
                    paths: vec![PathBuf::from("/tmp/direct-file.txt")],
                    pos: DROP_POS,
                }),
                EventResult::Handled
            );
            assert!(matches!(log.borrow().as_slice(), [DropCall::Commit { .. }]));
        });
    });
}
