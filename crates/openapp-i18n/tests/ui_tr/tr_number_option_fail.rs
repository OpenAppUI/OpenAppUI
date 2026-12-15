//! compile-FAIL fixture (card `w5-120b`) — `tr!("tidy-count", n = 3u64)` names a
//! message that passes an OPTION to NUMBER() (`minimumFractionDigits: 2`). The
//! runtime's NUMBER takes no options: it would print the literal "NUMBER()" and log
//! nothing. The macro refuses it at the call site, span-pointed, in the pinned
//! `.stderr`.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_tr.rs` (`tr_refuses_an_option_on_number`).

fn main() {
    let _ = openapp_i18n::tr!("tidy-count", n = 3u64);
}
