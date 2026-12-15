//! Source-presence witness for the Phase 5.3 `ListView` widget API (p5-3-15).
//!
//! ## Why a source-presence witness
//!
//! The Phase-D widgets (`VirtualList`/`ListView`/`TableView`) have NO
//! pre-authored `spec_red_p5_3_*` SOURCE-PRESENCE file in the planning RED
//! registry — they are behavioral-only. So this card AUTHORS its own
//! source-presence guard, mirroring the established idiom
//! (`spec_red_p5_3_virtual_list_api.rs`,
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_3_dynamic_api.rs`): read the owning
//! crate source via `std::fs::read_to_string`, strip comments, and assert the
//! FULL spec'd `ListView` public surface is present in live (comment-stripped)
//! code. This file references NO crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and asserts
//! presence STRUCTURALLY — NOT a compile error, NOT a missing-file panic
//! dressed as the assertion.
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! Before this card `crates/openapp-widgets/src/list_view.rs` is ABSENT
//! (`try_read_relative` returns `None` → the presence assertion fails cleanly,
//! NOT a missing-file panic). It greens on the SAME commit the `ListView`
//! surface lands. The load-bearing acceptance is the behavioral trio
//! `behav_p5_3_list_view_*`.
//!
//! ## Band-aid immunity
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment or commented-out stub cannot false-GREEN. The spec'd
//! signature fragments are pinned individually, not as a loose substring.
//!
//! ## AP#18 revert-replay
//!
//! Deleting `list_view.rs` (or removing the `pub struct ListView`, the
//! `pub fn list_view` constructor, OR the umbrella
//! `pub use list_view::{...}` re-export) must re-RED this witness.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions.
//!
//! ## Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md (behavioral row B18, p5-3-15
//! slice — SOURCE-PRESENCE registry entry authored at execution).

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `ListView` public surface lands in
//           crates/openapp-widgets/src/list_view.rs.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn list_view_public_api_present_with_full_signature() {
    let src = match try_read_relative("src/list_view.rs") {
        Some(s) => s,
        None => panic!(
            "RED (right reason): crates/openapp-widgets/src/list_view.rs is ABSENT — \
             the p5-3-15 ListView delegate must add it. (INDEX \
             docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        // Card `w5-24`: the view is generic over its selection key `K`
        // (default `usize`, the position-keyed selection of an unbound view).
        norm.contains("pub struct ListView<M, W, K = usize>"),
        "p5-3-15 / w5-24: src/list_view.rs must declare `pub struct ListView<M, W, K = usize>` \
         (the selection + scroll delegate over a ListModel-backed sequence), but it is \
         absent in live (comment-stripped) code."
    );
    assert!(
        norm.contains("pub fn list_view<M, W>("),
        "p5-3-15: src/list_view.rs must declare the free constructor \
         `pub fn list_view<M, W>(` but it is absent in live code."
    );
    // The per-row composition delegate (`Fn(&M::Item) -> W`), matching the
    // documented `item_template` surface (MODEL_VIEW.md §10 :392) + for_each's
    // `Fn(&T)`. Threaded through the constructor / `ListView::item_template`.
    // Card `w6-05b2-i` (the template contract sweep, coordinator GO): the row
    // template also takes the row's item state.
    assert!(
        norm.contains("item_template: impl Fn(&M::Item, ReadSignal<openapp_widget::ItemState>) -> W + 'static"),
        "p5-3-15: ListView's per-row composition param must be \
         `item_template: impl Fn(&M::Item, ReadSignal<openapp_widget::ItemState>) -> W + 'static` (the documented item_template \
         delegate, `&M::Item` to match the documented shape + for_each's `Fn(&T)`), but it \
         is absent in live code."
    );
    // The bound Selection owns its mode. The view retains its cursor without
    // a second builder that could silently mutate application state.
    assert!(norm.contains("pub fn selection<K2>(") && norm.contains("selection_cursor(&signal)"));
    assert!(
        !norm.contains("set_mode("),
        "binding may not reset the supplied mode"
    );
    // The row-height builder.
    assert!(
        norm.contains("pub fn row_height("),
        "p5-3-15: ListView must expose the `pub fn row_height(` builder (fixed per-row \
         height), but it is absent in live code."
    );
    // The programmatic scroll-into-view entry.
    assert!(
        norm.contains("pub fn scroll_to_index("),
        "p5-3-15: ListView must expose `pub fn scroll_to_index(` (drives \
         ScrollController::ensure_visible), but it is absent in live code."
    );
    // The view-side consumer bound the ListModel trait omits (DD-D), shared
    // with VirtualList.
    assert!(
        norm.contains("M: ListModel") || norm.contains("M: openapp_model::ListModel"),
        "p5-3-15: ListView must be bounded `M: ListModel`, but that bound is absent in \
         live code."
    );
    assert!(
        norm.contains("M::Item: Clone + 'static"),
        "p5-3-15: ListView must carry the view-side consumer bound `M::Item: Clone + \
         'static` (DD-D), but that bound is absent in live code."
    );
    // The read accessors the master/detail wiring + the behavioral witnesses
    // consume (the genuine `Selection` / `ScrollController` handles).
    assert!(
        norm.contains("pub fn selection_signal("),
        "p5-3-15: ListView must expose `pub fn selection_signal(` (the master/detail + \
         __test-support read accessor onto the live Selection), but it is absent in live code."
    );
    assert!(
        norm.contains("pub fn controller("),
        "p5-3-15: ListView must expose `pub fn controller(` (the ScrollController read \
         accessor), but it is absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `list_view` + `ListView` are re-exported from the
//           openapp-widgets umbrella (crates/openapp-widgets/src/lib.rs).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn list_view_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this witness \
             if the crate moved. (INDEX docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        norm.contains("pub mod list_view"),
        "p5-3-15: crates/openapp-widgets/src/lib.rs must declare `pub mod list_view;`, but \
         it is absent in live code."
    );
    // Match `list_view` + `ListView` as whole items inside a
    // `pub use list_view::{ ... };` block (robust to rustfmt wrapping).
    let reexports = |item: &str| -> bool {
        norm.contains("pub use list_view::{")
            && norm.split("pub use list_view::{").skip(1).any(|seg| {
                let list = seg.split("};").next().unwrap_or(seg);
                list.split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item)
            })
    };
    assert!(
        reexports("list_view"),
        "p5-3-15: the openapp-widgets umbrella must re-export the `list_view` constructor \
         via `pub use list_view::{{ ... list_view ... }};`, but it is absent in live code. \
         (AP#18: deleting this re-export must re-RED this guard.)"
    );
    assert!(
        reexports("ListView"),
        "p5-3-15: the openapp-widgets umbrella must re-export the `ListView` type via \
         `pub use list_view::{{ ... ListView ... }};`, but it is absent in live code."
    );
}
