use openapp_model::{ListModel, Page, PageLimits, PageRetention, PagedListModel};
use std::rc::Rc;

#[test]
fn evicted_payloads_are_freed_and_a_page_guard_does_not_keep_a_dropped_model_alive() {
    let model = PagedListModel::new(
        |record: &Rc<(u32, [u8; 4096])>| record.0,
        PageLimits::default()
            .max_pages(2)
            .max_items(2)
            .max_page_items(1),
    )
    .retention(PageRetention::EvictOldest);
    let mut weak = Vec::new();
    for id in 0..250 {
        let record = Rc::new((id, [0; 4096]));
        weak.push(Rc::downgrade(&record));
        model
            .admit(
                &model.request_next().unwrap(),
                Page::new(vec![record], Some(id + 1)),
            )
            .unwrap();
        assert!(model.len() <= 2);
        for old in weak.iter().take(weak.len().saturating_sub(2)) {
            assert!(old.upgrade().is_none(), "an evicted payload remains owned");
        }
    }
    let guard = model.retain_key(&249).unwrap();
    drop(model);
    assert!(weak.iter().all(|old| old.upgrade().is_none()));
    drop(guard);
}
