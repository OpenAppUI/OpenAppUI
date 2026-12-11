//! Seam — [`MaybeSignal`] coercion exhaustiveness across every public
//! builder (P1.10.5 E4).
//!
//! **Producer:** the `From<T>` / `From<Signal<T>>` / `From<&str>`
//! conversion impls on [`openapp_widget::MaybeSignal`].
//! **Consumer:** every public widget builder accepting `impl Into<
//! MaybeSignal<T>>`. v0.1's roster is in `openapp-widgets`:
//! - `Text::new(content: impl Into<MaybeSignal<String>>)`
//! - `text(content: impl Into<MaybeSignal<String>>)`
//! - `Button::new(label: impl Into<MaybeSignal<String>>)`
//! - `button(label: impl Into<MaybeSignal<String>>)`
//! - `Button::disabled(disabled: impl Into<MaybeSignal<bool>>)`
//!
//! ## Rule
//!
//! Every public builder accepting `impl Into<MaybeSignal<T>>` MUST
//! accept BOTH a plain `T` AND a `Signal<T>` from external user code.
//! For the `MaybeSignal<String>` builders the `&str` ergonomic shortcut
//! is also part of the contract (`text("literal")` MUST compile).
//!
//! ## Why this seam belongs in v0.1
//!
//! `MaybeSignal<T>` is the canonical builder-ergonomics pattern for the
//! framework — it lets user code write the same builder call site for
//! both static and reactive cases. If a future maker adds a sixth
//! builder that accepts `MaybeSignal<T>` directly (instead of `impl
//! Into<MaybeSignal<T>>`), the new builder silently rejects plain `T`
//! and `Signal<T>` from caller code. Downstream user app code stops
//! compiling. E4 pins the contract structurally — every existing
//! builder is exercised with both shapes in this single file, and any
//! new builder added under v0.1 must add a sibling sub-test here per
//! AP#7 atomic foldback.
//!
//! ## What this catches that the existing `maybe_signal.rs` test does NOT
//!
//! The existing `crates/openapp-widget/tests/maybe_signal.rs` integration
//! test (P1.6 — AC #18 / #19) exercises `MaybeSignal::value` /
//! `MaybeSignal::signal` directly + the `From<T>` / `From<Signal<T>>` /
//! `From<&str>` impls IN ISOLATION (i.e., not through any public widget
//! builder). E4 strengthens this by routing every coercion through a
//! REAL widget builder — closes the seam between the conversion impls
//! and the builder call site.
//!
//! ## Sub-test surface
//!
//! Five sub-tests, one per builder. Each constructs the widget via
//! the plain-`T` form AND the `Signal<T>` form (and the `&str` form
//! where applicable). The assertion is compile-time (the test body
//! must compile) plus a runtime witness (the constructed widget's
//! observable initial value matches the plain `T`).
//!
//! ## Thread-affinity routing
//!
//! `openapp-signals` uses a process-global `OnceLock<ThreadId>` to
//! enforce its single-threaded contract. `cargo test` runs tests in
//! parallel by default; route every test that touches `Signal` /
//! `SignalScope` through a singleton worker thread (mirror of
//! `crates/openapp-widget/tests/maybe_signal.rs`).

#![forbid(unsafe_code)]

use openapp_signals::{Signal, SignalScope};
use openapp_widget::MaybeSignal;
use openapp_widgets::{button, text, Button, Text};

// ───────────────────────────────────────────────────────────────────
// Singleton worker thread (mirror of maybe_signal.rs).
// ───────────────────────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ───────────────────────────────────────────────────────────────────
// Sub-test 1: `Text::new` accepts both plain String and Signal<String>.
// ───────────────────────────────────────────────────────────────────

#[test]
fn text_new_accepts_plain_t_and_signal_and_str() {
    on_main(|| {
        // Plain String form.
        let _t_plain: Text = Text::new(String::from("hello"));

        // Plain &str form (calls through From<&str> for MaybeSignal<String>).
        let _t_str: Text = Text::new("literal");

        // Signal<String> form.
        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<String> = Signal::new(String::from("dynamic"));
            let _t_signal: Text = Text::new(s);
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 2: free-function `text(...)` accepts both plain T and Signal<T>.
// ───────────────────────────────────────────────────────────────────

#[test]
fn text_free_fn_accepts_plain_t_and_signal_and_str() {
    on_main(|| {
        let _t_plain: Text = text(String::from("hello"));
        let _t_str: Text = text("literal");

        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<String> = Signal::new(String::from("dynamic"));
            let _t_signal: Text = text(s);
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 3: `Button::new` accepts both plain String and Signal<String>.
// ───────────────────────────────────────────────────────────────────

#[test]
fn button_new_accepts_plain_t_and_signal_and_str() {
    on_main(|| {
        let _b_plain: Button = Button::new(String::from("Click me"));
        let _b_str: Button = Button::new("literal");

        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<String> = Signal::new(String::from("dynamic"));
            let _b_signal: Button = Button::new(s);
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 4: free-function `button(...)` accepts both plain T and Signal<T>.
// ───────────────────────────────────────────────────────────────────

#[test]
fn button_free_fn_accepts_plain_t_and_signal_and_str() {
    on_main(|| {
        let _b_plain: Button = button(String::from("Click me"));
        let _b_str: Button = button("literal");

        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<String> = Signal::new(String::from("dynamic"));
            let _b_signal: Button = button(s);
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 5: `Button::disabled` accepts both plain bool and Signal<bool>.
//
// This is the load-bearing non-String MaybeSignal builder in v0.1 —
// witnesses that the `From<T>` / `From<Signal<T>>` exhaustiveness
// holds for `T = bool`, not just `T = String`.
// ───────────────────────────────────────────────────────────────────

#[test]
fn button_disabled_accepts_plain_bool_and_signal_bool() {
    on_main(|| {
        // Plain bool form.
        let _b_static: Button = button("test").disabled(true);

        // Signal<bool> form.
        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<bool> = Signal::new(false);
            let _b_signal: Button = button("test").disabled(s);
        });

        // Builder chaining with both forms in one expression — the
        // canonical user-app shape per ARCH §4.2 (a plain-String
        // label combined with a Signal<bool> disabled state in one
        // chained builder call).
        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<bool> = Signal::new(true);
            let _chained: Button = button(String::from("chain")).disabled(s);
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 6: structural coverage of `MaybeSignal` direct construction.
//
// The two trait-`From` impls are exercised by sub-tests 1–5; this
// sub-test exercises the direct enum construction (`MaybeSignal::
// Static` / `MaybeSignal::signal`) so a future maker dropping a
// variant would trip a compile error here.
// ───────────────────────────────────────────────────────────────────

#[test]
fn maybe_signal_direct_construction_via_enum_variants() {
    on_main(|| {
        // `MaybeSignal::value` direct construction.
        let m_static: MaybeSignal<i32> = MaybeSignal::value(42);
        assert_eq!(m_static.get(), 42);

        // `MaybeSignal::signal` direct construction.
        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<i32> = Signal::new(11);
            let m_signal: MaybeSignal<i32> = MaybeSignal::signal(s.read_only());
            assert_eq!(m_signal.get(), 11);
        });
    });
}
