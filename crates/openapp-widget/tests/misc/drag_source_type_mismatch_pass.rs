//! The matching declaration types compile through the real public door.
use openapp_widget::{DragSourceDecl, DropDecl};
#[derive(Clone)]
struct NoteId(u64);
fn wire_drag_pair<T: 'static>(_source: &DragSourceDecl<T>, _target: &DropDecl<T>) {}
#[test]
fn drag_source_type_mismatch_compiles_and_runs() {
    let source = DragSourceDecl::new(|_| NoteId(1));
    let target = DropDecl::new(|payload: NoteId, _| assert_eq!(payload.0, 1));
    wire_drag_pair(&source, &target);
}
