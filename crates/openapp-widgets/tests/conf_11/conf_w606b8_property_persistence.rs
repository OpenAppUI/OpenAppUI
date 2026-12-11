//! Failure persistence is exercised with a real shrink and a fresh runner.
use crate::common::property::PropertyRunner;
use proptest::{
    prelude::*,
    test_runner::{Config, RngSeed, TestError},
};
#[test]
fn a_shrunk_failure_is_persisted_and_replayed_before_new_cases() {
    let path =
        std::env::temp_dir().join(format!("openapp-b8-regression-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let config = || Config {
        cases: 1,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(73),
        ..Config::default()
    };
    let mut first = PropertyRunner::new(config(), None, path.clone());
    let generated = std::cell::RefCell::new(Vec::new());
    let result = first.run(&(10u32..1000), |n| {
        generated.borrow_mut().push(n);
        prop_assert!(persistence_oracle(n), "deliberate persistence control");
        Ok(())
    });
    assert!(
        matches!(result, Err(TestError::Fail(_, 10))),
        "the minimized case is pinned: {result:?}"
    );
    let saved = std::fs::read_to_string(&path)
        .expect("the shared door must persist the actual failure seed and shrunk case");
    assert!(saved.contains("shrunk = 10"), "{saved}");
    let observed = std::cell::RefCell::new(Vec::new());
    let mut replay_config = config();
    replay_config.cases = 0;
    replay_config.rng_seed = RngSeed::Fixed(999);
    let mut fresh = PropertyRunner::new(replay_config, None, path.clone());
    fresh
        .run(&(10u32..1000), |n| {
            observed.borrow_mut().push(n);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        observed.borrow().first(),
        generated.borrow().first(),
        "the saved seed replays the original case before any new master-seed cases"
    );
    // The same-day deterministic leg for the deliberately generated minimized case.
    assert!(!persistence_oracle(10));
    assert!(persistence_oracle(9));
    std::fs::remove_file(path).unwrap();
}

fn persistence_oracle(n: u32) -> bool {
    n < 10
}
