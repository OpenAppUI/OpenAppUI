//! findable-v2 Card C2 — production-widget `as_findable` resolution.
//!
//! A REAL production widget (`Text`) mounted in a `WidgetArena` resolves
//! its live `&dyn Findable` DIRECTLY off `arena.get(id).as_findable()`
//! (the object-safe first-class hook) with NO `FindableRegistry`
//! registration and NO bridge closure, and `find()` returns the widget's
//! own matches against its live content.
//!
//! # AP#18 revert-replay target
//!
//! The load-bearing production change is `Text`'s `as_findable`
//! override returning `Some(self)` (Card C2). Neuter it (`as_findable`
//! → `None`) and `w.as_findable().is_some()` flips RED on its
//! assertion. This is a PRODUCTION override (not an in-test double), so
//! the revert-replay exercises the shipped code path.

use openapp_geo::WidgetId;
use openapp_widget::{FindMatch, FindOptions, Widget, WidgetArena};
use openapp_widgets::text;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Resolve the `&dyn Findable` for the widget at `id` through the
/// first-class `as_findable` hook — the production resolution path.
fn resolve_find(arena: &WidgetArena, id: WidgetId, query: &str) -> Vec<FindMatch> {
    let w: &dyn Widget = arena.get(id).expect("mounted widget is reachable");
    let findable = w
        .as_findable()
        .expect("a real Text widget resolves &dyn Findable off &dyn Widget via as_findable");
    findable.find(query, FindOptions::default())
}

/// A production `Text` widget mounted in the arena is reachable as
/// `&dyn Findable` via `as_findable` with no registry registration, and
/// searches its own live content.
#[test]
fn real_text_widget_resolves_findable_via_as_findable() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let (id, _h) = arena.insert_dyn(Box::new(text("hello world")));

        // Reachable + searchable purely through the hook.
        let w: &dyn Widget = arena.get(id).expect("mounted Text is reachable");
        assert!(
            w.as_findable().is_some(),
            "Text::as_findable must resolve Some(self) — the AP#18 load-bearing \
             production override"
        );

        let matches = resolve_find(&arena, id, "world");
        assert_eq!(matches.len(), 1, "one 'world' in 'hello world'");
        assert_eq!(matches[0], FindMatch::bytes(6..11));

        // Multi-occurrence: two 'o' in "hello world".
        let os = resolve_find(&arena, id, "o");
        assert_eq!(
            os.len(),
            2,
            "two 'o' resolved via the live as_findable reach"
        );
    });
}
