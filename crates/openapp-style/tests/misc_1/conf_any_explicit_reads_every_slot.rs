//! `StyleSlots::any_explicit` reads every slot: it is `false` on an empty
//! carrier and `true` as soon as any one slot is declared. The builders that
//! write the slots are tested in openapp-widget
//! (`conf_styleable_builders_materialize_slots`).

use openapp_style::{Style, StyleSlots};

#[test]
fn any_explicit_is_true_as_soon_as_one_slot_is_declared() {
    assert!(!StyleSlots::<Style>::default().any_explicit());
    let declare: [fn(&mut StyleSlots<Style>); 5] = [
        |slots| slots.base = Some(Style::default()),
        |slots| slots.hover = Some(Style::default()),
        |slots| slots.focus = Some(Style::default()),
        |slots| slots.active = Some(Style::default()),
        |slots| slots.disabled = Some(Style::default()),
    ];
    for (index, declare) in declare.into_iter().enumerate() {
        let mut slots = StyleSlots::<Style>::default();
        declare(&mut slots);
        assert!(slots.any_explicit(), "slot {index} is not read");
    }
}
