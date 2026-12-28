//! Heat 2 lane D — U5-10: OS file drops are a `DroppedFiles` payload received
//! through the one reception door, `MountCtx::drop_target(DropDecl<DroppedFiles>)`.
//! `resolve` is the filter, `on_enter` / `on_leave` the hover, the handler the
//! commit; the runtime's FileHovered / FileHoveredCancelled / FileDrop arms map
//! onto the same enter / leave / commit path as in-app drags.
//!
//! COMPILE-GATED: registered in `main.rs` by the U5-10 implementation commit
//! (`DroppedFiles` does not exist at base).
//!
//! Driven through the production runtime (`WidgetApp` + `HeadlessHarness`
//! file-drop dispatch).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::UiEvent;
use openapp_test_worker::on_main;
use openapp_widget::{
    DropDecl, DropPlacement, DroppedFiles, MountCtx, PaintCtx, Renderable, Widget, WidgetApp,
};

#[derive(Default)]
struct Log {
    enters: Cell<usize>,
    leaves: Cell<usize>,
    commits: RefCell<Vec<Vec<PathBuf>>>,
}

/// A full-window probe receiving `.txt` drops only (the `resolve` filter).
struct Probe(Rc<Log>);
impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Probe {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        let (enter, leave, commit) = (self.0.clone(), self.0.clone(), self.0.clone());
        mount.drop_target(
            DropDecl::new(move |files: DroppedFiles, _| {
                commit.commits.borrow_mut().push(files.paths)
            })
            .resolve(|files: &DroppedFiles, _| {
                files
                    .paths
                    .iter()
                    .all(|p| p.extension().is_some_and(|e| e == "txt"))
                    .then_some(DropPlacement::Accept)
            })
            .enter_probe_for_test(move |_| enter.enters.set(enter.enters.get() + 1))
            .leave_probe_for_test(move || leave.leaves.set(leave.leaves.get() + 1)),
        );
    }
}

type Harness = openapp_platform::headless::HeadlessHarness<WidgetApp>;

fn mounted() -> (Harness, Rc<Log>) {
    let log = Rc::new(Log::default());
    let probe = Probe(log.clone());
    let mut h = openapp_widget::test_support::MountSpec::new(Size {
        width: 200.0,
        height: 120.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(probe)));
    for _ in 0..3 {
        let _ = h.tick();
    }
    (h, log)
}

fn at() -> openapp_geo::Point {
    openapp_geo::Point::new(40.0, 40.0)
}

fn txt() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/fixtures/notes.txt"),
        PathBuf::from("/fixtures/todo.txt"),
    ]
}

#[test]
fn hover_then_cancel_balances_enter_and_leave_without_a_commit() {
    on_main(|| {
        let (mut h, log) = mounted();
        h.dispatch_event(&UiEvent::FileHovered {
            paths: txt(),
            pos: at(),
        });
        assert_eq!(
            log.enters.get(),
            1,
            "an accepted file hover enters the DropDecl target once"
        );
        assert_eq!(log.leaves.get(), 0);
        h.dispatch_event(&UiEvent::FileHoveredCancelled);
        assert_eq!(
            (log.enters.get(), log.leaves.get()),
            (1, 1),
            "cancel balances the enter with exactly one leave"
        );
        assert!(
            log.commits.borrow().is_empty(),
            "a cancelled hover never commits"
        );
    });
}

#[test]
fn a_drop_commits_exactly_once_with_its_paths() {
    on_main(|| {
        let (mut h, log) = mounted();
        h.dispatch_event(&UiEvent::FileHovered {
            paths: txt(),
            pos: at(),
        });
        h.dispatch_event(&UiEvent::FileDrop {
            paths: txt(),
            pos: at(),
        });
        assert_eq!(
            *log.commits.borrow(),
            vec![txt()],
            "the drop commits once, carrying the dropped paths"
        );
        assert_eq!(
            (log.enters.get(), log.leaves.get()),
            (1, 1),
            "the drop ends the hover with one balancing leave"
        );
        // A second, unrelated drop is its own single commit.
        h.dispatch_event(&UiEvent::FileHovered {
            paths: txt(),
            pos: at(),
        });
        h.dispatch_event(&UiEvent::FileDrop {
            paths: txt(),
            pos: at(),
        });
        assert_eq!(log.commits.borrow().len(), 2, "one commit per drop");
        assert_eq!((log.enters.get(), log.leaves.get()), (2, 2));
    });
}

#[test]
fn a_payload_refused_by_resolve_fires_neither_enter_nor_commit() {
    on_main(|| {
        let (mut h, log) = mounted();
        let png = vec![PathBuf::from("/fixtures/photo.png")];
        h.dispatch_event(&UiEvent::FileHovered {
            paths: png.clone(),
            pos: at(),
        });
        h.dispatch_event(&UiEvent::FileDrop {
            paths: png,
            pos: at(),
        });
        assert_eq!(log.enters.get(), 0, "a refused payload never enters");
        assert_eq!(log.leaves.get(), 0, "and so never leaves");
        assert!(
            log.commits.borrow().is_empty(),
            "a refused payload never commits"
        );
    });
}
