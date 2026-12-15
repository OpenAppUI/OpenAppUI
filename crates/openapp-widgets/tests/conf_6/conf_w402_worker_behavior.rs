//! w4-02: the shared worker preserves ownership, panic transfer and testkit naming.
//! Source-presence REDs live separately in conf_w402_test_worker; these exercise
//! the approved leaf API once it exists. No nested on_main invocation is made.
#![forbid(unsafe_code)]

use std::panic::{catch_unwind, panic_any};
use std::sync::{Arc, Barrier};
use std::thread::{self, ThreadId};

use openapp_test_worker::on_main;

#[test]
fn worker_moves_a_non_clone_input_and_returns_its_owned_result() {
    struct OwnedInput {
        label: String,
        values: Box<[u32; 4]>,
    }
    let input = OwnedInput {
        label: "owned on caller".into(),
        values: Box::new([3, 5, 8, 0]),
    };
    let allocation = (&*input.values as *const [u32; 4]) as usize;
    let caller = thread::current().id();
    let (worker, result) = on_main(move || {
        let mut input = input;
        input.label.push_str("; changed on worker");
        input.values[3] = 13;
        (thread::current().id(), input)
    });
    assert_ne!(
        worker, caller,
        "on_main ran inline instead of on the worker"
    );
    assert_eq!(result.label, "owned on caller; changed on worker");
    assert_eq!(*result.values, [3, 5, 8, 13]);
    assert_eq!(
        (&*result.values as *const [u32; 4]) as usize,
        allocation,
        "the owned allocation must make the round trip, not a replacement copy"
    );
}

#[derive(Debug, PartialEq, Eq)]
struct PanicPayload {
    sequence: u32,
    message: String,
}

#[test]
fn panic_payloads_survive_both_doors_and_the_same_worker_accepts_the_next_job() {
    let worker = on_main(|| thread::current().id());
    for use_testkit in [false, true] {
        let sequence = if use_testkit { 2 } else { 1 };
        let caught = catch_unwind(move || {
            let fail = move || {
                panic_any(PanicPayload {
                    sequence,
                    message: "typed payload, not formatted text".into(),
                });
            };
            if use_testkit {
                openapp_widgets_testkit::on_main(fail);
            } else {
                on_main(fail);
            }
        });
        let payload = caught
            .expect_err("the caller must receive the worker's panic")
            .downcast::<PanicPayload>()
            .unwrap_or_else(|_| panic!("panic payload type was changed"));
        assert_eq!(
            *payload,
            PanicPayload {
                sequence,
                message: "typed payload, not formatted text".into()
            }
        );
        let (after, value) = on_main(|| (thread::current().id(), 37_u32));
        assert_eq!(
            after, worker,
            "panic killed or replaced the singleton worker"
        );
        assert_eq!(value, 37, "a panic poisoned later result delivery");
    }
}

#[test]
fn concurrent_leaf_and_testkit_callers_share_one_worker_thread() {
    const CALLERS: usize = 4;
    let worker = on_main(|| thread::current().id());
    let ready = Arc::new(Barrier::new(CALLERS + 1));
    let callers: Vec<_> = (0..CALLERS)
        .map(|_| {
            let ready = Arc::clone(&ready);
            thread::spawn(move || {
                let caller = thread::current().id();
                ready.wait();
                let direct = on_main(|| thread::current().id());
                let adapted = openapp_widgets_testkit::on_main(|| thread::current().id());
                (caller, direct, adapted)
            })
        })
        .collect();
    ready.wait();
    for caller in callers {
        let (caller, direct, adapted) = caller.join().expect("calling thread panicked");
        assert_ne!(direct, caller, "a caller ran its job inline");
        assert_eq!(direct, worker, "the leaf created a worker per caller");
        assert_eq!(adapted, worker, "testkit retained an independent worker");
    }
}

fn forwarded_dump_directory(name: Option<&str>) -> (ThreadId, Option<std::path::PathBuf>) {
    let builder = thread::Builder::new();
    let builder = match name {
        Some(name) => builder.name(name.into()),
        None => builder,
    };
    builder
        .spawn(|| {
            openapp_widgets_testkit::on_main(|| {
                (
                    thread::current().id(),
                    openapp_platform::headless::test_name()
                        .map(|name| openapp_env::failure_dump_dir(&name)),
                )
            })
        })
        .expect("spawn a caller with the requested name")
        .join()
        .expect("named caller panicked")
}

#[test]
fn testkit_forwards_each_callers_failure_name_and_clears_an_unnamed_caller() {
    let worker = on_main(|| thread::current().id());
    for (name, component) in [
        ("w4-02::first case", "w4-02__first_case"),
        ("w4-02::second case", "w4-02__second_case"),
    ] {
        let (observed_worker, directory) = forwarded_dump_directory(Some(name));
        assert_eq!(observed_worker, worker, "the adapter used a second queue");
        let directory = directory.expect("testkit did not forward the calling thread's name");
        assert_eq!(
            directory.file_name().and_then(|s| s.to_str()),
            Some(component)
        );
        assert_eq!(
            directory
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str()),
            Some("headless-failures")
        );
    }
    let (observed_worker, directory) = forwarded_dump_directory(None);
    assert_eq!(observed_worker, worker);
    assert!(
        directory.is_none(),
        "unnamed caller inherited an earlier test's dump path: {directory:?}"
    );
}
