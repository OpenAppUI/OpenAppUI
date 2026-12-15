//! compile-PASS fixture (card `w5-120b`) — `tr!("plain-count", n = 3u64)` COMPILES
//! although the same bundle holds `tidy-count`, which passes an option to NUMBER():
//! the refusal is per call site, so one bad message does not break the others.
//!
//! Driven by `t.pass(...)` in `tests/ui_tr.rs` (`tr_refuses_an_option_on_number`,
//! fixture root `tests/fixtures/i18n_number_options`).

fn main() {
    let msg = openapp_i18n::tr!("plain-count", n = 3u64);
    let s: &str = msg.as_ref();
    assert!(!s.is_empty());
}
