use openapp_widget::DropDecl;
struct NoteId;
struct TabId;
fn main() {
    let _target=DropDecl::<NoteId>::new(|_payload:TabId,_pos|{});
}
