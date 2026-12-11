//! Heat 3 lane D — U5-15 S2: hu-02's automatic failure dump resolves under
//! the ONE dump policy, `<openapp_env::dump_dir root>/headless-failures/<test>`,
//! so `OPENAPP_DUMP_DIR` redirects it with every other test dump.
//!
//! With `OPENAPP_DUMP_DIR` pointed at a fresh temp root, a harness that is
//! alive while its owner panics must leave its bundle (`frame.png`, the
//! annotated frame, layout / AX / report) in exactly one test directory under
//! `<root>/headless-failures/`. RED at base: the bundle lands under
//! `<target>/headless-failures/`, outside the policy root.

#[allow(unused_imports)]
use crate::common;
use common::{mount, on_main};
use openapp_geo::Size;
use openapp_widgets::container;

#[test]
fn a_panicking_test_s_failure_dump_lands_under_the_dump_dir_root() {
    on_main(|| {
        let root =
            std::env::temp_dir().join(format!("h3-u5-15-failure-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("temp dump root");
        // SAFETY: nextest process-per-test; no concurrent env readers.
        unsafe { openapp_trace::test_env::set_test_env("OPENAPP_DUMP_DIR", &root) };

        let h = mount(
            Size {
                width: 48.0,
                height: 24.0,
            },
            container,
        );
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _owned = h;
            panic!("probe: the owner of a live harness fails");
        }));

        // SAFETY: as above.
        unsafe { openapp_trace::test_env::remove_test_env("OPENAPP_DUMP_DIR") };
        assert!(unwound.is_err(), "the probe closure panicked");

        let failures = root.join("headless-failures");
        let bundles: Vec<std::path::PathBuf> = std::fs::read_dir(&failures)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.join("frame.png").is_file())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            bundles.len(),
            1,
            "U5-15 S2: the failure bundle lands under <OPENAPP_DUMP_DIR>/headless-failures/<test> \
             (looked in {}; found {bundles:?})",
            failures.display()
        );
        for name in ["frame.png", "frame.annotated.png", "layout.txt", "ax.txt"] {
            assert!(
                bundles[0].join(name).is_file(),
                "the bundle holds {name}: {}",
                bundles[0].display()
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    });
}
