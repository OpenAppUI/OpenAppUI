//! Source-presence witness for the Phase 5.3 `VirtualList` widget API
//! (p5-3-14). The card's optional AP#18 belt-and-braces anchor — it GREENS on
//! the SAME commit the widget lands (the load-bearing gate is the behavioral
//! trio `behav_p5_3_virtual_list_*`).
//!
//! ## Why a source-presence witness
//!
//! Before p5-3-14, `VirtualList`/`virtual_list` are ABSENT, so a behavioral
//! RED cannot compile (there is no `virtual_list` to call). The repo's
//! established idiom for an absent-but-specified API
//! (`spec_red_p5_3_for_each_api.rs`, `spec_red_arch-s3-interaction-primitives.rs`)
//! is a SOURCE-PRESENCE guard: read the owning crate source via
//! `std::fs::read_to_string`, strip comments, and assert the FULL spec'd
//! signature/symbol is present in live (comment-stripped) code. This file
//! references NO crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`),
//! so it COMPILES regardless and asserts presence structurally — NOT a compile
//! error, NOT a missing-file panic dressed as the assertion.
//!
//! ## Band-aid immunity
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED from the source before
//! matching, so a doc-comment or commented-out stub cannot false-GREEN this.
//! The full spec'd `pub fn virtual_list<M, W>(...)` head + return type +
//! where-bounds are pinned in fragments, not a loose substring.
//!
//! ## AP#18 revert-replay
//!
//! Deleting (reverting) the landed `pub fn virtual_list` signature, the
//! `pub struct VirtualList`, OR the umbrella `pub use virtual_list::{...}`
//! re-export must re-RED this witness.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions.
//!
//! ## Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md (behavioral row B18).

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
// Guard 1 — `pub fn virtual_list<M, W>(...) -> VirtualList<M, W>` + the
//           `pub struct VirtualList<M, W>` land in
//           crates/openapp-widgets/src/virtual_list/widget.rs.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn virtual_list_public_api_present_with_full_signature() {
    let src = match try_read_relative("src/virtual_list/widget.rs") {
        Some(s) => s,
        None => panic!(
            "RED (right reason): crates/openapp-widgets/src/virtual_list/widget.rs is ABSENT \
             — the p5-3-14 VirtualList widget must add it. (INDEX \
             docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        norm.contains("pub struct VirtualList<M, W>"),
        "p5-3-14: src/virtual_list/widget.rs must declare `pub struct VirtualList<M, W>` \
         (one widget / one Taffy node over a ListModel-backed sequence), but it is absent \
         in live (comment-stripped) code."
    );
    assert!(
        norm.contains("pub fn virtual_list<M, W>("),
        "p5-3-14: src/virtual_list/widget.rs must declare the free constructor \
         `pub fn virtual_list<M, W>(` but it is absent in live code."
    );
    // Card `w6-05b2-i` (the template contract sweep, coordinator GO): the row
    // template also takes the row's item state.
    assert!(
        norm.contains("item_template: impl Fn(&M::Item, ReadSignal<ItemState>) -> W + 'static"),
        "p5-3-14: virtual_list's second param must be \
         `item_template: impl Fn(&M::Item, ReadSignal<ItemState>) -> W + 'static` (the per-row composition surface, \
         `&M::Item` to match the documented item_template), but it is absent in live code."
    );
    assert!(
        norm.contains(") -> VirtualList<M, W>"),
        "p5-3-14: virtual_list must return `VirtualList<M, W>`, but the spec'd return type \
         is absent in live code."
    );
    // The view-side consumer bound the ListModel trait omits lives here (DD-D).
    assert!(
        norm.contains("M: ListModel") || norm.contains("M: openapp_model::ListModel"),
        "p5-3-14: VirtualList must be bounded `M: ListModel`, but that bound is absent in \
         live code."
    );
    assert!(
        norm.contains("M::Item: Clone + 'static"),
        "p5-3-14: VirtualList must carry the view-side consumer bound `M::Item: Clone + \
         'static` (DD-D — the ListModel trait omits it; it lives at the use site), but that \
         bound is absent in live code."
    );
    assert!(
        norm.contains("W: Widget") || norm.contains("W: openapp_widget::Widget"),
        "p5-3-14: VirtualList's per-row type must be bounded `W: Widget`, but that bound is \
         absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `virtual_list` + `VirtualList` are re-exported from the
//           openapp-widgets umbrella (crates/openapp-widgets/src/lib.rs).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn virtual_list_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this witness \
             if the crate moved. (INDEX docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        norm.contains("pub mod virtual_list"),
        "p5-3-14: crates/openapp-widgets/src/lib.rs must declare `pub mod virtual_list;`, but \
         it is absent in live code."
    );
    // Match `virtual_list` + `VirtualList` as whole items inside a
    // `pub use virtual_list::{ ... };` block (robust to rustfmt wrapping).
    let reexports = |item: &str| -> bool {
        norm.contains("pub use virtual_list::{")
            && norm.split("pub use virtual_list::{").skip(1).any(|seg| {
                let list = seg.split("};").next().unwrap_or(seg);
                list.split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item)
            })
    };
    assert!(
        reexports("virtual_list"),
        "p5-3-14: the openapp-widgets umbrella must re-export the `virtual_list` constructor \
         via `pub use virtual_list::{{ ... virtual_list ... }};`, but it is absent in live \
         code. (AP#18: deleting this re-export must re-RED this guard.)"
    );
    assert!(
        reexports("VirtualList"),
        "p5-3-14: the openapp-widgets umbrella must re-export the `VirtualList` type via \
         `pub use virtual_list::{{ ... VirtualList ... }};`, but it is absent in live code."
    );
}
