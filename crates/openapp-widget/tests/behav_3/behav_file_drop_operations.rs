//! An OS file drag carries paths, not an offer: the runtime does not learn
//! which operations the source application permits, and nothing is taken from
//! the source by handing the paths over. So a file drag offers every
//! operation, and the target's own declaration and the modifiers held decide
//! the one a drop reports.
//!
//! Driven through the production runtime (`WidgetApp` + the headless
//! file-drop dispatch).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{Modifiers, UiEvent};
use openapp_test_worker::on_main;
use openapp_widget::{
    DragOperation, DragOperations, DropDecl, DroppedFiles, MountCtx, PaintCtx, Renderable, Widget,
    WidgetApp,
};

type Commits = Rc<RefCell<Vec<DragOperation>>>;

/// A full-window probe whose drop declaration the test chooses.
struct Probe(DropDecl<DroppedFiles>);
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
        mount.drop_target(self.0.clone());
    }
}

type Harness = openapp_platform::headless::HeadlessHarness<WidgetApp>;

fn mounted(decl: DropDecl<DroppedFiles>) -> Harness {
    let probe = Probe(decl);
    let mut h = openapp_widget::test_support::MountSpec::new(Size {
        width: 200.0,
        height: 120.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(probe)));
    for _ in 0..3 {
        let _ = h.tick();
    }
    h
}

/// A target that reports the operation each drop was negotiated to.
fn operation_aware(commits: &Commits) -> DropDecl<DroppedFiles> {
    let commits = commits.clone();
    DropDecl::with_operation(move |_: DroppedFiles, context| {
        commits.borrow_mut().push(context.operation)
    })
}

fn drop_files(h: &mut Harness) {
    let at = openapp_geo::Point::new(40.0, 40.0);
    let paths = vec![PathBuf::from("/fixtures/notes.txt")];
    h.dispatch_event(&UiEvent::FileHovered {
        paths: paths.clone(),
        pos: at,
    });
    h.dispatch_event(&UiEvent::FileDrop { paths, pos: at });
}

/// The modifier that asks for a copy on this host (Option on macOS, Control
/// elsewhere: `DragOperations::negotiate`).
fn copy_modifier() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::ALT
    } else {
        Modifiers::CTRL
    }
}

#[test]
fn a_file_drop_with_the_copy_modifier_held_reaches_an_operation_aware_target_as_a_copy() {
    on_main(|| {
        let commits = Commits::default();
        let mut h = mounted(operation_aware(&commits));
        h.dispatch_event(&UiEvent::ModifiersChanged {
            modifiers: copy_modifier(),
        });
        drop_files(&mut h);
        assert_eq!(
            *commits.borrow(),
            [DragOperation::Copy],
            "the user asked for a copy and the target permits one"
        );
    });
}

#[test]
fn a_copy_only_target_receives_a_file_drop() {
    on_main(|| {
        let commits = Commits::default();
        let mut h = mounted(operation_aware(&commits).operations(DragOperations::COPY));
        drop_files(&mut h);
        assert_eq!(
            *commits.borrow(),
            [DragOperation::Copy],
            "an import target that only copies still takes files"
        );
    });
}

#[test]
fn without_a_modifier_a_file_drop_reports_the_targets_first_permitted_operation() {
    on_main(|| {
        let commits = Commits::default();
        let mut h = mounted(operation_aware(&commits));
        drop_files(&mut h);
        assert_eq!(*commits.borrow(), [DragOperation::Move]);
    });
}

#[test]
fn a_move_only_target_still_refuses_a_file_drop_that_asks_for_a_copy() {
    on_main(|| {
        let dropped = Rc::new(RefCell::new(0));
        let count = dropped.clone();
        let mut h = mounted(DropDecl::new(move |_: DroppedFiles, _| {
            *count.borrow_mut() += 1
        }));
        h.dispatch_event(&UiEvent::ModifiersChanged {
            modifiers: copy_modifier(),
        });
        drop_files(&mut h);
        assert_eq!(
            *dropped.borrow(),
            0,
            "a requested operation the target does not permit is refused, not replaced"
        );
        h.dispatch_event(&UiEvent::ModifiersChanged {
            modifiers: Modifiers::NONE,
        });
        drop_files(&mut h);
        assert_eq!(*dropped.borrow(), 1);
    });
}
