//! All source forms and explicit retained state are reachable through the prelude.
use openapp::prelude::*;
use openapp_test_worker::on_main;

#[test]
fn dynamic_accepts_owned_and_borrowed_signal_sources() {
    on_main(|| {
        let key = Signal::new(3_usize);
        let state = Signal::new(String::from("draft"));
        let _: openapp::Dynamic<usize> = dynamic(&key, state, |_, draft| {
            text_field_bound(draft.clone()).build()
        })
        .flex_grow(0.0);
        let _: openapp::Dynamic<usize> = dynamic(key.clone(), (), |_, _| container());
        let read = key.read_only();
        let _: openapp::Dynamic<usize> = dynamic(&read, (), |_, _| container());
        let _: openapp::Dynamic<usize> = dynamic(read, (), |_, _| container());
        let computed = derived(move || key.get() % 2);
        let _: openapp::Dynamic<usize> = dynamic(computed, (), |_, _| container());
    });
}
