//! Audit W7 / A5-25 — `watch_translator` / `watch_bundles` must NOT spawn a
//! fresh `Box::leak`'d notify debouncer (a watcher thread + fs subscriptions
//! with no handle to stop it) on EVERY call. Repeat watches of the same root
//! SET dedup to a single watcher + pump entry (mirroring the openapp-style
//! `THEME_MEMO` per-path dedup).
//!
//! ── Observable (band-aid-immune, deterministic — no fs timing) ─────────────
//!
//! The pump registry IS the per-root-set memo: `watch_translator` registers one
//! entry per DISTINCT watched root set only AFTER its debouncer is live, so the
//! registered-entry count is a faithful proxy for "number of watchers spawned".
//! `__watch_pump_len_for_test()` reads that count. N calls for the SAME root set
//! must grow it by exactly ONE (deduped); the pre-fix code grew it by N (a fresh
//! leaked debouncer + pump entry per call).
//!
//! Measured as a DELTA around the N calls so the thread-local registry's prior
//! contents (other tests on the shared worker thread) don't affect the result;
//! a freshly-created unique tempdir root set is never pre-registered, so the
//! first call registers 1 and the rest dedup to 0.
//!
//! RED on the pre-fix tree (no Step-0 dedup): delta == N (each call leaks).
//! GREEN post-fix (per-root-set dedup): delta == 1.
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the delta==1 assertion.
//! Run named:
//! `cargo nextest run -p openapp-i18n --features hot-reload \
//!    -E 'test(seam_i18n_hot_reload_watcher_dedup::)'`

use openapp_geo::Locale;
use openapp_i18n::{__watch_pump_len_for_test, install_locale_service, watch_translator};
use openapp_signals::SignalScope;
use serial_test::serial;
use tempfile::TempDir;

// ── Singleton-worker harness (the signals runtime + the hot-reload pump
// registry are main-thread-pinned / thread-local, so every job — the watch
// calls AND the count reads — must run on ONE consistent thread). Mirrors the
// sibling `seam_i18n_hot_reload_*` files. ──

use openapp_test_worker::on_main;

/// How many times we re-watch the SAME root set. The dedup must collapse all of
/// them onto a single watcher.
const N: usize = 4;

#[test]
#[serial(i18n_hot_reload)]
fn repeat_watch_of_same_root_set_registers_one_watcher_not_n() {
    let delta = on_main(|| {
        SignalScope::new().run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };

            // A fresh, unique tempdir root seeded with a valid `.ftl` so the
            // initial parse succeeds and the watcher actually spawns.
            let temp = TempDir::new().expect("tempdir");
            let root = temp.path().to_path_buf();
            let locale = Locale::EN_US;
            let locale_dir = root.join(locale.as_bcp47());
            std::fs::create_dir_all(&locale_dir).expect("mkdir locale dir");
            std::fs::write(locale_dir.join("app.ftl"), "welcome = Hi\n").expect("seed .ftl");

            let service = install_locale_service(locale.clone());

            let before = __watch_pump_len_for_test();
            let roots = [root];
            for _ in 0..N {
                watch_translator(std::slice::from_ref(&locale), &roots, &[], &service)
                    .expect("watch_translator on a valid initial .ftl");
            }
            let after = __watch_pump_len_for_test();

            // Keep the tempdir alive until all watches are registered.
            drop(temp);
            after - before
        })
    });

    assert_eq!(
        delta, 1,
        "{N} watch_translator calls for the SAME root set must register exactly ONE pump \
         entry + spawn ONE debouncer (per-root-set dedup, A5-25); the pre-fix code leaked a \
         fresh Box::leak'd debouncer (watcher thread + fs subscriptions) + a duplicate pump \
         entry on every call, so the delta would be {N}"
    );
}
