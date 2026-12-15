use openapp_signals::{Signal, SignalBinding, SignalRuntime};
use std::panic::{catch_unwind, AssertUnwindSafe};
#[derive(Clone, Debug, PartialEq)]
struct Item {
    id: u64,
    title: String,
    count: u32,
}
fn item(id: u64) -> Item {
    Item {
        id,
        title: format!("Item {id}"),
        count: 0,
    }
}
fn source() -> (Signal<Vec<Item>>, SignalBinding<Option<Item>>) {
    let source = Signal::new(vec![item(1), item(2)]);
    let binding = source.item_by_key(1, |item| item.id);
    (source, binding)
}
fn title(binding: &SignalBinding<Option<Item>>) -> SignalBinding<String> {
    binding
        .present_or(item(1))
        .project(|i| i.title.clone(), |i, title| i.title = title)
}
#[test]
fn follows_identity_through_reorder_and_sibling_insertion_without_flush() {
    let (source, binding) = source();
    let title = title(&binding);
    source.update(|items| {
        items.reverse();
        items.insert(0, item(3));
    });
    assert!(title.set_if_changed("edited".into()));
    assert_eq!(
        source.peek(),
        vec![
            item(3),
            item(2),
            Item {
                title: "edited".into(),
                ..item(1)
            }
        ]
    );
}
#[test]
fn absence_is_immediate_and_never_inserts_or_deletes() {
    let (source, binding) = source();
    let title = title(&binding);
    assert!(!binding.set_if_changed(None));
    assert_eq!(source.peek().len(), 2);
    source.update(|items| items.retain(|i| i.id != 1));
    assert_eq!(binding.peek(), None);
    assert!(!binding.set_if_changed(Some(item(1))));
    assert!(!title.set_if_changed("late".into()));
    assert!(binding.begin_edit().is_none());
    assert!(title.begin_edit().is_none());
    assert_eq!(source.peek(), vec![item(2)]);
    assert_eq!(title.peek(), "Item 1", "explicit presentation fallback");
}
#[test]
fn ambiguous_keys_and_identity_changes_refuse_writes() {
    let (source, binding) = source();
    assert!(!binding.set_if_changed(Some(item(7))));
    assert_eq!(source.peek(), vec![item(1), item(2)]);
    source.update(|items| items.push(item(1)));
    assert_eq!(binding.peek(), None);
    assert!(!title(&binding).set_if_changed("ambiguous".into()));
    assert!(binding.begin_edit().is_none());
    assert_eq!(source.peek(), vec![item(1), item(2), item(1)]);
}
#[test]
fn logical_restore_does_not_revive_expired_gesture_writers() {
    let (source, binding) = source();
    let title = title(&binding);
    let edit = title.begin_edit().unwrap();
    let expired = edit.binding().clone();
    edit.commit();
    source.update(|items| items.retain(|i| i.id != 1));
    source.update(|items| items.push(item(1))); // same logical entity restored
    assert!(!expired.set_if_changed("expired".into()));
    assert!(title.set_if_changed("restored".into()));
    assert_eq!(binding.peek().unwrap().title, "restored");
}
#[test]
fn nested_field_writes_preserve_latest_siblings_and_recheck_removal() {
    let (source, binding) = source();
    let title = title(&binding);
    title.update_if_changed(|value| {
        source.update(|items| items[0].count = 42);
        *value = "outer".into();
    });
    assert_eq!(binding.peek().unwrap().count, 42);
    assert_eq!(binding.peek().unwrap().title, "outer");
    assert!(!title.update_if_changed(|value| {
        source.update(|items| items.retain(|i| i.id != 1));
        *value = "deleted during callback".into();
    }));
    assert_eq!(source.peek(), vec![item(2)]);
}
#[test]
fn tracking_noops_and_panics_use_existing_binding_contract() {
    let (source, binding) = source();
    let title = title(&binding);
    let read = title.read_only();
    source.update(|items| items[0].title = "external".into());
    SignalRuntime::flush();
    assert_eq!(read.peek(), "external");
    assert!(!title.set_if_changed("external".into()));
    assert!(
        catch_unwind(AssertUnwindSafe(|| title.update_if_changed(|value| {
            *value = "unpublished".into();
            panic!("user edit");
        })))
        .is_err()
    );
    assert_eq!(title.peek(), "external");
}
#[test]
fn presence_is_rechecked_after_custom_owner_acquires_the_gesture() {
    let source = Signal::new(Some(1_u32));
    let writer = source.clone();
    let binding = SignalBinding::from(source.clone()).with_edit(move || {
        writer.set(None);
        Some(openapp_signals::SignalEdit::new(
            SignalBinding::from(writer.clone()),
            |_| {},
        ))
    });
    assert!(binding.present_or(0).begin_edit().is_none());
    assert_eq!(source.peek(), None);
}

#[test]
fn item_projection_keeps_the_original_owners_validation() {
    let source = Signal::new(vec![item(1)]);
    let write = source.clone();
    let owner = SignalBinding::with_writer(source.read_only(), move |items: Vec<Item>| {
        if items.iter().any(|item| item.title.len() > 10) {
            return false;
        }
        write.set_if_changed(items)
    });
    let binding = owner.item_by_key(1, |item| item.id);
    assert!(!title(&binding).set_if_changed("Rejected by the owner".into()));
    assert_eq!(source.peek(), vec![item(1)]);
    assert!(title(&binding).set_if_changed("Accepted".into()));
}
