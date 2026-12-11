//! INTENTIONAL RED — Phase 6 p6-08 (spell-check runtime/worker) BEHAVIORAL
//! acceptance witness, **deliverable #2** (the password gate, Chain B) — the
//! ARCH §9.12:4466 / `CRATES.md:1119` "no spell-check on a password field"
//! contract.
//!
//! # What it pins (band-aid-immune observable, AP#15)
//!
//! TWO `text_field` widgets over the SAME misspelled-word model, both wired to a
//! COUNTING test-double `SpellCheckProvider` whose `check_word` increments a
//! shared `Arc<AtomicUsize>`:
//!
//! - widget A is `password(true)`  → its provider's `check_word` is called ZERO
//!   times (the gate spawns no worker, allocates no closure — gating UPSTREAM of
//!   the spawn, the strongest form of the contract);
//! - widget B is `password(false)` → its provider's `check_word` is called
//!   `> 0` times (proving the counting double IS reached when NOT a password
//!   field — so widget A's zero is the GATE working, not a dead test that never
//!   spawns anything).
//!
//! The observable is a real shared `AtomicUsize` the production `check_word`
//! increments — not a flag / return-value proxy. A band-aid that gates inside
//! `check_word` (instead of upstream of the spawn) would still record a call and
//! fail widget A's `== 0`.
//!
//! # AP#18 revert-replay (stated for the maker)
//!
//! Reverting the password gate (removing `if self.password { return; }` upstream
//! of the spawn in `TextField::run_spellcheck_pass`) makes the password widget
//! spawn a pass → its counting double records ≥1 `check_word` → the `== 0`
//! assertion re-REDs.
//!
//! is_red = false — GREEN acceptance test authored AT EXECUTION against the
//! landed widget-side `run_spellcheck_pass` (with the password gate).
//!
//! Registry: docs/build/phase6-RichText/INDEX.md § Behavioral witnesses, card
//! p6-08. Spec: p6-08-spellcheck-runtime-worker.md (Acceptance gate,
//! Deliverable #2). Sibling password contract:
//! `tests/text_field_password_redaction.rs` (must stay GREEN — this is a SECOND
//! password contract, not a regression of the redaction one).
//!
//! Gated `#[cfg(feature = "spellcheck")]`. Run:
//! `cargo test -p openapp-widgets --features spellcheck --test p6_08_password_disables_spellcheck`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::Locale;
use openapp_text::{EditHistory, SpellCheckProvider, WordVerdict};
use openapp_widgets::text_field;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A counting double: records every `check_word` into a shared atomic, and
/// reports the configured words misspelled (so a non-gated pass genuinely runs
/// the scan). `Send + 'static` so it crosses to the worker.
struct CountingProvider {
    calls: Arc<AtomicUsize>,
}
impl SpellCheckProvider for CountingProvider {
    fn check_word(&self, word: &str, _locale: &Locale) -> WordVerdict {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if word == "teh" {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _word: &str, _locale: &Locale, _max: usize) -> Vec<String> {
        Vec::new()
    }
    fn supports_locale(&self, _locale: &Locale) -> bool {
        true
    }
}

const MODEL_TEXT: &str = "I think teh cat";

#[test]
fn password_field_makes_zero_check_word_calls() {
    on_main(|| {
        // The noop reference spawner runs `spawn_blocking` SYNCHRONOUSLY on the
        // caller thread — so a NON-gated pass reaches the counting provider's
        // `check_word` deterministically within `run_spellcheck_pass`, and a
        // GATED pass reaches nothing. Also installs the MainThreadProxy.
        install_spawner(noop_spawner());

        // Widget A — password(true): the gate must suppress the pass entirely.
        let count_password = Arc::new(AtomicUsize::new(0));
        let field_password =
            text_field(EditHistory::new(openapp_text::GapBuffer::from(MODEL_TEXT)))
                .password(true)
                .build();
        field_password.run_spellcheck_pass_for_test(
            CountingProvider {
                calls: Arc::clone(&count_password),
            },
            Locale::EN_US,
        );

        // Widget B — password(false): the pass must run and reach the provider.
        let count_plain = Arc::new(AtomicUsize::new(0));
        let field_plain = text_field(EditHistory::new(openapp_text::GapBuffer::from(MODEL_TEXT)))
            .password(false)
            .build();
        field_plain.run_spellcheck_pass_for_test(
            CountingProvider {
                calls: Arc::clone(&count_plain),
            },
            Locale::EN_US,
        );

        // Band-aid-immune observable #1 (the contract): ZERO check_word calls on
        // the password field, regardless of provider — the gate is upstream of
        // the worker spawn.
        assert_eq!(
            count_password.load(Ordering::Relaxed),
            0,
            "a password(true) field must make ZERO SpellCheckProvider::check_word \
             calls (the gate spawns no worker — ARCH §9.12:4466 / CRATES.md:1119)"
        );

        // Band-aid-immune observable #2 (the live-wire control): the SAME setup
        // WITHOUT password DOES reach the counting double — so the zero above is
        // the gate working, not a dead test that never spawns anything.
        assert!(
            count_plain.load(Ordering::Relaxed) > 0,
            "a password(false) field MUST reach the provider's check_word (proving \
             the counting double is wired and the password zero is the gate, not a \
             never-spawned no-op). Got 0 calls on the plain field."
        );
    });
}
