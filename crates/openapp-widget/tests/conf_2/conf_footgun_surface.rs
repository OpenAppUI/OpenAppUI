//! The public-surface half of the input, reactivity and custom-widget footgun
//! fixes, read from the umbrella's API baseline (`api/openapp.txt`, the
//! listing `cargo xtask api-baseline` writes for every `openapp::` path).
//!
//! Each arm pins one shape the app can rely on, not a rendering detail:
//! - a chord's modifier policy is an argument of the chord constructor, never
//!   a builder that is a silent no-op on every other filter;
//! - the signal-keyed combinators accept a read-only signal (`derived`
//!   outputs, `*_signal()` getters), not only an owned writable `Signal`;
//! - a `Resource` hands out its `Loadable` state, so `loadable` / `dynamic`
//!   compose with it;
//! - a drop target's hover is a declared signal, not an `on_*` callback;
//! - the `DirtyBits` snapshot has no mutators (they changed a detached copy);
//! - `KeyClaim` has one matching rule and `Container::keys` takes the same
//!   reactive claim the editors take;
//! - `key_pressed` means one thing: every key that reached the widget. The
//!   editors' claimed-keys event is `key_claimed`.

use std::path::PathBuf;

fn api() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The baseline line for `item` (the text before the first `: `), exactly one.
fn line<'a>(api: &'a str, item: &str) -> &'a str {
    let prefix = format!("{item}: ");
    let hits: Vec<&str> = api.lines().filter(|l| l.starts_with(&prefix)).collect();
    assert_eq!(
        hits.len(),
        1,
        "expected exactly one baseline line for `{item}`, got {hits:#?}"
    );
    hits[0]
}

fn absent(api: &str, item: &str) {
    let prefix = format!("{item}: ");
    let hits: Vec<&str> = api.lines().filter(|l| l.starts_with(&prefix)).collect();
    assert!(
        hits.is_empty(),
        "`{item}` must not be public, found {hits:#?}"
    );
}

#[test]
fn a_chord_takes_its_modifier_policy_at_construction() {
    let api = api();
    absent(&api, "openapp::EventFilter::with_match_mode");
    let chord = line(&api, "openapp::EventFilter::key_chord");
    assert!(
        chord.contains("match_mode: openapp::ModifierMatch"),
        "the modifier policy is a key_chord argument: {chord}"
    );
}

#[test]
fn signal_keyed_combinators_accept_a_read_signal() {
    let api = api();
    for item in [
        "openapp::dynamic",
        "openapp::dynamic",
        "openapp::crossfade_from",
        "openapp::suspend",
        "openapp::loadable",
        "openapp::debounce",
    ] {
        let l = line(&api, item);
        let params = l.split_once('(').map(|(_, rest)| rest).unwrap_or(l);
        let first = params.split(", ").next().unwrap_or(params);
        assert!(
            first.contains("impl convert::Into<openapp::ReadSignal<"),
            "`{item}` must take `impl Into<ReadSignal<_>>` so a derived output or a \
             `*_signal()` getter is accepted: {l}"
        );
    }
}

#[test]
fn a_resource_hands_out_its_loadable_state() {
    let api = api();
    let l = line(&api, "openapp::ScopedResource::state_signal");
    assert!(
        l.contains("-> openapp::ReadSignal<openapp::Loadable<T, E>>"),
        "{l}"
    );
}

#[test]
fn a_drop_target_declares_its_hover_as_a_signal() {
    let api = api();
    absent(&api, "openapp::DropDecl::on_enter");
    absent(&api, "openapp::DropDecl::on_leave");
    let l = line(&api, "openapp::DropDecl::hovered");
    // A writable binding (a whole Signal or a projected field), never a callback.
    assert!(
        l.contains("hovered: impl convert::Into<openapp::SignalBinding<bool>>"),
        "{l}"
    );
}

#[test]
fn the_dirty_bits_snapshot_has_no_mutators() {
    let api = api();
    let mutators: Vec<&str> = api
        .lines()
        .filter(|l| l.starts_with("openapp::DirtyBits::"))
        .filter(|l| l.contains("::mark_") || l.contains("::clear"))
        .collect();
    assert!(
        mutators.is_empty(),
        "a DirtyBits value is a detached snapshot; a public mutator changes nothing live: {mutators:#?}"
    );
}

#[test]
fn key_claims_match_one_way_everywhere() {
    let api = api();
    let keys = line(&api, "openapp::Container::keys");
    assert!(
        keys.contains("impl convert::Into<openapp::MaybeSignal<openapp::KeyClaim>>"),
        "Container::keys takes the same reactive claim the editors take: {keys}"
    );
    absent(&api, "openapp::KeyClaim::claims_shortcut");
    let claims = line(&api, "openapp::KeyClaim::claims");
    assert!(
        claims.contains("modifiers: &openapp::Modifiers"),
        "one matching rule decides a key and its modifiers together: {claims}"
    );
}

#[test]
fn key_pressed_means_every_key_that_reached_the_widget() {
    let api = api();
    line(&api, "openapp::Container::key_pressed");
    for (old, new) in [
        (
            "openapp::TextFieldBuilder::key_pressed",
            "openapp::TextFieldBuilder::key_claimed",
        ),
        (
            "openapp::TextAreaBuilder::key_pressed",
            "openapp::TextAreaBuilder::key_claimed",
        ),
        (
            "openapp::SheetView::key_pressed",
            "openapp::SheetView::key_claimed",
        ),
        (
            "openapp::SheetView::editor_key_pressed",
            "openapp::SheetView::editor_key_claimed",
        ),
    ] {
        absent(&api, old);
        line(&api, new);
    }
}

/// A childless widget with no size door is refused in every build. The
/// refusal used to sit under `#[cfg(debug_assertions)]`, so a release build
/// laid the widget out at zero size without a word. The check is a source read
/// because a test binary is a debug build: it pins that no debug-only gate
/// governs the refusal.
#[test]
fn a_doorless_leaf_is_refused_in_every_build() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/shadow.rs");
    let src =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let lines: Vec<&str> = src.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.contains("is a childless widget with no size door"))
        .expect("the door-less refusal is in shadow.rs");
    // The refusal's enclosing statement: walk up to the `if` that guards it.
    let guard = (0..at)
        .rev()
        .find(|&i| {
            lines[i]
                .trim_start()
                .starts_with("if contribution.is_none() && kids.is_empty()")
        })
        .expect("the refusal is guarded by the door-less leaf predicate");
    let gated = lines[guard.saturating_sub(3)..guard]
        .iter()
        .chain(lines[guard..at].iter())
        .any(|l| l.contains("cfg(debug_assertions)"));
    assert!(
        !gated,
        "the door-less leaf refusal must not be compiled out of release builds"
    );
}
