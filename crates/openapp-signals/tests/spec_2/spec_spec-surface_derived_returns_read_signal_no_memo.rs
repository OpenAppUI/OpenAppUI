//! SPEC-SURFACE WITNESS 2 — `derived` returns `ReadSignal<T>`; there is still
//! NO separate `Memo<T>` type (CRATES.md L815/821; ARCH §4.2; lib.rs "derived
//! returns `ReadSignal<T>` — there is no separate `Memo<T>` type").
//!
//! # RE-BASELINED for the N2 fix (2026-07-27)
//!
//! This witness used to pin the OPPOSITE half of one line: that the handle
//! `derived` returns is a plain `Signal<T>` **including its mutators**, driven
//! through `set`/`update` and asserted to stick. That was the wave-2
//! adversarial finding **N2**, owner-adjudicated as a real defect:
//!
//! * a derived's output cell is written ONLY by its own recompute, and the
//!   recompute only runs when a **dep** is dirty;
//! * so `d.set(999)` did not merely "work" — it STUCK. Nothing recomputed it
//!   back, and downstream subscribers were notified as if the injected value
//!   had been derived. Silent graph corruption, no panic, no diagnostic.
//!
//! The blessed fix is TYPE-LEVEL: `derived` returns `ReadSignal<T>` — same
//! cell, same owning token, same subscription behavior, `get`/`peek`/`id`/
//! `downgrade`/`clone` and **no** write surface. The old
//! `derived_handle_accepts_full_signal_surface` test is therefore not
//! "weakened" — its subject is now a compile error, and the contract it
//! guarded has inverted. This file pins the NEW contract at full strength.
//!
//! # What survives unchanged
//!
//! The "ONE cell type, no `Memo<T>`" half of the spec is untouched and is
//! pinned harder than before: `Signal::read_only()` yields the SAME
//! `SignalId` as the source handle, and a derived's handle is the ordinary
//! owning token — one cell type, two handle types, no third `Memo` cell.
//!
//! # How the pins work
//!
//!   1. STATIC type pin — `let doubled: ReadSignal<i32> = derived(..)`. If
//!      `derived` ever went back to `Signal<T>` (or grew a `Memo<T>`), this
//!      annotation fails to compile and the file will not build → RED.
//!   2. BEHAVIORAL pin — the ordered `Vec<i32>` of values read back through
//!      the returned handle across explicit `set`/`flush` cycles on the DEP.
//!      Real signal state, not a bool.
//!   3. SOURCE-PRESENCE pin (the house AP#15 idiom for a compile-time
//!      contract; this workspace does not use trybuild) — the production
//!      sources are `include_str!`'d and asserted to contain no route back to
//!      a writable handle. See `read_only_handle_has_no_write_route`.
//!
//! Multi-`#[test]` binary: bodies route through the singleton `on_main`
//! worker. Run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// `derived(...)` is statically typed `ReadSignal<T>` (the `let doubled:
/// ReadSignal<i32>` annotation is the compile-time pin) AND is reactive:
/// changing its dependency + flushing updates the value read back through
/// the returned handle's `peek`.
#[test]
fn derived_binds_as_read_signal_and_is_reactive() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let count = Signal::new(2_i32);
            // STATIC TYPE PIN — must be exactly `ReadSignal<i32>`: NOT
            // `Signal<i32>` (finding N2) and NOT a `Memo<i32>`.
            let doubled: ReadSignal<i32> = derived({
                let count = count.clone();
                move || count.get() * 2
            });

            SignalRuntime::flush();

            let mut seen: Vec<i32> = Vec::new();
            seen.push(doubled.peek()); // 4

            count.set(5);
            SignalRuntime::flush();
            seen.push(doubled.peek()); // 10

            count.update(|c| *c += 5); // 10
            SignalRuntime::flush();
            seen.push(doubled.peek()); // 20

            assert_eq!(
                seen,
                vec![4, 10, 20],
                "the value read back through the derived's returned \
                 ReadSignal<i32> must follow its dependency across flushes."
            );
        });
    });
}

/// The returned handle carries the whole READ surface — `get`, `peek`,
/// `clone` (co-owning), `id`, `downgrade`/`upgrade` — and every one of them
/// observes the same cell. This is the positive half of the N2 contract: the
/// fix removed the mutators and nothing else.
#[test]
fn derived_handle_carries_the_full_read_surface() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let base = Signal::new(7_i32);
            let mirror: ReadSignal<i32> = derived({
                let base = base.clone();
                move || base.get()
            });
            SignalRuntime::flush();

            let twin = mirror.clone();
            let weak = mirror.downgrade();

            assert_eq!(mirror.peek(), 7, "peek");
            assert_eq!(mirror.get(), 7, "get (subscribing read, no computation)");
            assert_eq!(twin.peek(), 7, "a clone co-owns the SAME cell");
            assert_eq!(twin.id(), mirror.id(), "…and reports the same identity");
            assert_eq!(
                weak.upgrade().expect("owners alive").peek(),
                7,
                "the weak observer upgrades while an owner lives"
            );

            base.set(9);
            SignalRuntime::flush();
            assert_eq!(
                (mirror.peek(), twin.peek()),
                (9, 9),
                "every handle sees the recompute — one cell, many handles"
            );
        });
    });
}

/// ONE cell type, TWO handle types — not a separate `Memo` cell.
/// `Signal::read_only()` produces a `ReadSignal` over the SAME cell (equal
/// `SignalId`, live value sharing), which is exactly what `derived` mints for
/// its output.
#[test]
fn read_only_is_the_same_cell_not_a_second_one() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let src = Signal::new(1_i32);
            let ro = src.read_only();
            assert_eq!(
                ro.id(),
                src.id(),
                "read_only() is a VIEW: same cell, same identity — there is no \
                 second cell and no `Memo<T>` type in this crate"
            );
            src.set(42);
            assert_eq!(ro.peek(), 42, "the view observes the owner's write");
        });
    });
}

/// SOURCE-PRESENCE pin (AP#15) for the compile-time half of N2: there is **no
/// route** from a read-only handle back to a writable one.
///
/// A behavioral test cannot express "this does not compile", and this
/// workspace does not use trybuild, so the contract is pinned against the
/// production source text. The routes a regression could take are each
/// asserted absent:
///
///   * `derived` / `derived_with_eq` returning `Signal<T>` again;
///   * a mutator (`set` / `update` / `set_write`) appearing on `ReadSignal`;
///   * any `ReadSignal` method HANDING OUT a `Signal<T>` (the private
///     `as_signal` helper is the single permitted spelling — no `pub`);
///   * `WeakReadSignal::upgrade` yielding a `Signal<T>`, or a
///     `From<ReadSignal<T>> for Signal<T>` conversion.
#[test]
fn read_only_handle_has_no_write_route() {
    const READ_SIGNAL_SRC: &str = include_str!("../../src/read_signal.rs");
    const DERIVED_SRC: &str = include_str!("../../src/derived.rs");
    const LIB_SRC: &str = include_str!("../../src/lib.rs");

    // 1. `derived` + `derived_with_eq` return the read-only handle.
    assert!(
        DERIVED_SRC.contains(
            "pub fn derived<T: Clone + MemoEq + 'static>(f: impl Fn() -> T + 'static) -> ReadSignal<T>"
        ),
        "N2: `derived` must return `ReadSignal<T>` — a `Signal<T>` return puts \
         every mutator back in scope on a cell only the recompute may write"
    );
    assert!(
        DERIVED_SRC.contains("pub fn derived_with_eq<T: Clone + 'static>(")
            && DERIVED_SRC.contains(
                ") -> ReadSignal<T> {\n    assert_main_thread();\n    derived_core(f, eq)"
            ),
        "N2: `derived_with_eq` must return `ReadSignal<T>` too — the escape \
         hatch must not be the hole"
    );

    // 2. No mutator on the read-only handle. (`set`/`update` are the public
    //    mutators; `set_write` is the crate-internal one they share.)
    for mutator in ["fn set", "fn update", "fn set_write"] {
        assert!(
            !READ_SIGNAL_SRC.contains(mutator),
            "N2: `read_signal.rs` must not define `{mutator}` — `ReadSignal` \
             is read-only BY CONSTRUCTION, which is the whole fix"
        );
    }

    // 3. Nothing hands a writable `Signal<T>` back out. The one permitted
    //    occurrence is the PRIVATE `as_signal` helper (it exists so the read
    //    methods can reuse `Signal`'s implementations); every other
    //    `-> Signal<` in this file would be an escape.
    let signal_returns: Vec<&str> = READ_SIGNAL_SRC
        .lines()
        .map(str::trim)
        .filter(|l| l.contains("-> Signal<"))
        .collect();
    assert_eq!(
        signal_returns,
        vec!["fn as_signal(&self) -> Signal<T> {"],
        "N2: the ONLY function in `read_signal.rs` that may produce a writable \
         `Signal<T>` is the private `as_signal` helper (note: no `pub`). Any \
         other `-> Signal<` — including a `pub fn as_signal` — is a laundering \
         route straight through the read-only guarantee. Found: {signal_returns:?}"
    );
    assert!(
        !READ_SIGNAL_SRC.contains("for Signal<T> {\n    fn from(s: ReadSignal<T>)"),
        "N2: there must be no `From<ReadSignal<T>> for Signal<T>` — the \
         narrowing conversion is ONE-WAY"
    );

    // 4. The weak round trip yields a READ-ONLY handle.
    assert!(
        READ_SIGNAL_SRC.contains("pub fn upgrade(&self) -> Option<ReadSignal<T>>"),
        "N2: `WeakReadSignal::upgrade` must return `Option<ReadSignal<T>>` — a \
         weak round trip that handed back a `Signal<T>` would re-open the write"
    );

    // 5. Still no `Memo<T>` type anywhere in the public surface. Comment
    //    are blanked first (the one lexer) — this file's own banner and lib.rs's
    //    module doc both say the WORDS "no separate `Memo<T>` type", which is the
    //    contract, not a violation of it.
    let lib = openapp_test_source::walk::lex(LIB_SRC).expect("source-presence input must lex");
    let memo_code: Vec<&str> = lib
        .without_comments()
        .lines()
        .map(str::trim)
        // `MemoEq` / `memo_eq` are the memo-EQUALITY tier (finding P1), not a
        // memo CELL type — mask them before looking for a bare `Memo`.
        .filter(|l| l.replace("MemoEq", "").contains("Memo"))
        .collect();
    assert!(
        memo_code.is_empty(),
        "the crate ships ONE cell type with two handles; a `Memo<T>` type \
         would contradict CRATES.md L815/821. Found in code: {memo_code:?}"
    );
}
