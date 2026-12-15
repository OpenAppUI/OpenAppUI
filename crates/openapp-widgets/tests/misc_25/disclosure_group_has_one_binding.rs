//! A `DisclosureGroup` has ONE expanded input: the caller's `Signal<bool>`
//! handed to `new` / `disclosure_group`. A second builder that rebinds it, or a
//! `default_expanded(bool)` that writes the caller's signal at construction,
//! are two more spellings of the same state, and the latter mutates app state
//! as a side effect of building a view.

use crate::public_baseline::declarations;

#[test]
fn the_expanded_state_is_bound_once_and_never_written_by_a_builder() {
    let writer = declarations("openapp::DisclosureGroup::default_expanded");
    assert!(
        writer.is_empty(),
        "a builder still writes the caller's expanded signal at construction: {writer:?}"
    );
    let rebind = declarations("openapp::DisclosureGroup::expanded");
    assert!(
        rebind.is_empty(),
        "the expanded signal still has a second binding door beside `new`: {rebind:?}"
    );
    let new = declarations("openapp::DisclosureGroup::new");
    assert!(
        new.iter()
            .any(|line| line.contains("expanded: impl convert::Into<openapp::SignalBinding<bool>>")),
        "`DisclosureGroup::new` must stay the one binding of the expanded signal: {new:?}"
    );
}
