use std::{cell::Cell, rc::Rc};

struct Counted(Rc<Cell<usize>>);
impl Clone for Counted {
    fn clone(&self) -> Self {
        self.0.set(self.0.get() + 1);
        Self(self.0.clone())
    }
}

#[test]
fn explicit_captures_clone_once_when_constructed_and_release_with_closure() {
    let clones = Rc::new(Cell::new(0));
    let value = Counted(clones.clone());
    let callback = openapp::clone_capture!([value], move || value.0.get());
    assert_eq!(clones.get(), 1);
    assert_eq!(callback(), 1);
    assert_eq!(callback(), 1);
    assert_eq!(Rc::strong_count(&clones), 3);
    drop(callback);
    assert_eq!(Rc::strong_count(&clones), 2);
}

#[test]
fn prelude_supports_multiple_captures_and_moves_unlisted_values_normally() {
    use openapp::prelude::*;
    let left = Rc::new(Cell::new(1));
    let right = Rc::new(Cell::new(2));
    let owned = String::from("moved");
    let callback = clone_capture!([left, right,], move |amount: i32| {
        left.set(left.get() + amount);
        right.set(right.get() + amount);
        owned.len()
    });
    assert_eq!(callback(3), 5);
    assert_eq!((left.get(), right.get()), (4, 5));
}

#[test]
fn borrowed_retained_state_uses_the_same_clone_resolution_as_handwritten_code() {
    let callback = {
        let text = String::from("retained");
        let text = &text;
        openapp::clone_capture!([text], move || text)
    };
    let owned: String = callback();
    assert_eq!(owned, "retained");
}
