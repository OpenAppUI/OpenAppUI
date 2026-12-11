//! Architecture-conformance guard for openapp-widgets (Phase 2 deliverable).
//!
//! Pins the DOCUMENTED public-API shape of `FindOptions` as surfaced by
//! text_area.rs. SOURCE-PRESENCE test: reads the target file via
//! CARGO_MANIFEST_DIR and asserts text_area.rs RE-EXPORTS `FindOptions` from
//! its single owner (openapp-text) rather than redefining the struct.

use std::fs;

fn read_text_area() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/text_area.rs"))
        .expect("openapp-widgets/src/text_area.rs must be readable")
}

// GUARD: openapp-widgets text_area.rs RE-EXPORTS `FindOptions` from openapp-text
// — single-definition discipline (p2-10-findbar-cmdf-dispatcher.md:40 dropped the
// local FindOptions; findable.rs:50 is the sole owner).
//
// docs/CRATES.md §Crate 9 enumerates `FindOptions` among the symbols reachable
// through text_area.rs's public API. That enumeration is satisfied by a
// re-export, NOT by a second definition: P2.10 intentionally DROPPED the local
// `FindOptions` (p2-10-findbar-cmdf-dispatcher.md:40), and `pub struct
// FindOptions` is owned by openapp-text/src/findable.rs:50. text_area.rs:70
// correctly surfaces it via `pub use openapp_text::FindOptions;`. This guard
// pins that re-export so a future refactor cannot silently redefine the struct
// (which would violate single-definition discipline).
#[test]
fn text_area_reexports_find_options_per_crates_md() {
    let src = read_text_area();
    assert!(
        src.contains("pub use openapp_text::FindOptions;"),
        "text_area.rs must re-export `FindOptions` from its single owner \
         openapp-text (`pub use openapp_text::FindOptions;`); the struct is \
         defined in openapp-text/src/findable.rs and the local copy was \
         intentionally dropped in P2.10 (p2-10-findbar-cmdf-dispatcher.md:40). \
         Re-introducing `pub struct FindOptions` here violates single-definition \
         discipline."
    );
}
