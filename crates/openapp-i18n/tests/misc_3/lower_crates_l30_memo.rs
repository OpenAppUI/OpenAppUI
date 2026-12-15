// Included by the owning private module to exercise the actual sink/helper.
use super::*;
#[test]
fn lower_crates_l30_memo_bounds_failures_and_hits() {
    let memo = RefCell::new(FormatterMemo::new());
    for key in 0..CAPACITY * 3 {
        assert_eq!(memoize(&memo, key, || None::<usize>), None);
    }
    assert_eq!(memo.borrow().0.len(), CAPACITY);
    assert_eq!(memo.borrow().0.front().unwrap().0, CAPACITY * 2);
    assert_eq!(
        memoize(&memo, CAPACITY * 3 - 1, || panic!(
            "cached failure must be reused"
        )),
        None
    );
    assert_eq!(memoize(&memo, 0, || Some(42)), Some(42));
    assert_eq!(
        memoize(&memo, 0, || panic!("cached success must be reused")),
        Some(42)
    );
    assert_eq!(memo.borrow().0.len(), CAPACITY);
}
#[test]
fn lower_crates_l30_normalized_keys_preserve_extensions() {
    let a = Locale::from_bcp47("EN-us");
    let b = Locale::from_bcp47("en-US");
    assert_eq!(
        normalized_locale(&a).to_string(),
        normalized_locale(&b).to_string()
    );
    let arab = Locale::from_bcp47("ar-u-nu-arab");
    let latin = Locale::from_bcp47("ar-u-nu-latn");
    assert_ne!(
        normalized_locale(&arab).to_string(),
        normalized_locale(&latin).to_string()
    );
}

#[test]
fn lower_crates_l30_panics_are_not_cached() {
    let memo = RefCell::new(FormatterMemo::new());
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        memoize(&memo, "broken", || -> Option<usize> {
            panic!("constructor failed")
        })
    }));
    assert!(failed.is_err());
    assert!(memo.borrow().0.is_empty());
    assert_eq!(memoize(&memo, "broken", || Some(7)), Some(7));
}
