//! HARD-RED architecture-conformance guards for the
//! `arch-s14-error-handling` audit chunk (ARCHITECTURE.md §14.1 Error
//! Handling), layout-crate findings.
//!
//! Each test pins a DOCUMENTED-but-missing Phase 3 feature on
//! `openapp-layout`'s `LayoutError`. They are written as SOURCE-PRESENCE
//! checks: they read `src/error.rs` via `CARGO_MANIFEST_DIR` and assert
//! the spec'd variant / `From` impl substring is present. They COMPILE
//! today, FAIL today (the symbols are absent), and turn GREEN when the
//! feature lands per `docs/ARCHITECTURE.md` §14.1.
//!
//! Source-presence (rather than a call into the missing symbols) is used
//! because the spec'd variants/impl are ABSENT — constructing
//! `LayoutError::LayoutEngine { .. }` or relying on the `From` impl in a
//! compiling test is impossible while they do not exist, and a
//! non-compiling test is forbidden (it would break the whole crate's test
//! build).

use std::fs;

/// Read a file relative to this crate's manifest dir (`crates/openapp-layout`).
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Strip Rust block + line comments so substring checks match only real
/// source. (The `LayoutError` doc-comment already mentions
/// `taffy::TaffyError` and the words "engine"/"constraint", so unstripped
/// checks would false-green.)
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// SPEC-RED: LayoutError::LayoutEngine { message: String } variant — ARCH §14.1 L5375
//
// ARCHITECTURE.md §14.1 declares:
//     pub enum LayoutError {
//         LayoutEngine { message: String },   // wraps taffy::TaffyError via From
//         ConstraintViolation(String),
//         ...
//     }
// The current enum (src/error.rs) has only `Taffy(String)` and
// `UnknownChild(String)`. This test reads the source (comments stripped)
// and requires a struct-variant `LayoutEngine { message: String }`.
// Greens when the variant is added.
#[test]
fn layout_error_has_layout_engine_variant() {
    let src = strip_comments(&read_src("src/error.rs"));
    let has_variant = src.contains("LayoutEngine")
        && src.contains("message:")
        && src.split("LayoutEngine").skip(1).any(|seg| {
            // Find the immediately-following `{ ... }` and check it
            // declares a `message: String` field.
            if let Some(open) = seg.find('{') {
                if let Some(close) = seg[open..].find('}') {
                    let body = &seg[open..open + close];
                    return body.contains("message") && body.contains("String");
                }
            }
            false
        });
    assert!(
        has_variant,
        "ARCH §14.1 L5375: LayoutError must declare a `LayoutEngine {{ message: String }}` \
         struct variant; src/error.rs (comments stripped) does not contain it.\nSource:\n{}",
        src
    );
}

// SPEC-RED: LayoutError::ConstraintViolation(String) variant — ARCH §14.1 L5376
//
// ARCHITECTURE.md §14.1 declares a `ConstraintViolation(String)` variant on
// `LayoutError`. The current enum has only `Taffy(String)` and
// `UnknownChild(String)`. Greens when the variant is added.
#[test]
fn layout_error_has_constraint_violation_variant() {
    let src = strip_comments(&read_src("src/error.rs"));
    assert!(
        src.contains("ConstraintViolation(String)") || src.contains("ConstraintViolation (String)"),
        "ARCH §14.1 L5376: LayoutError must declare a `ConstraintViolation(String)` \
         variant; src/error.rs (comments stripped) does not contain it.\nSource:\n{}",
        src
    );
}

// Q38 BOUNDARY (inverted spec-red): NO `impl From<taffy::TaffyError> for
// LayoutError` may exist — ARCH §14.1 opening rule (L5550-5552) + Q38.
//
// This guard was first written as a spec-red asserting the §14.1 example's
// `impl From<taffy::TaffyError> for LayoutError` *should* exist. The
// PHASE3_GAP_RESOLUTION middle-path (C21/C22/C23) settled the opposite: that
// impl is FORBIDDEN. ARCHITECTURE.md §14.1's own opening rule says public
// error enums NEVER embed foreign types, and Q38 forbids `taffy::*` in any
// `pub` signature (a trait-impl method signature included). The identical
// `impl From<winit::error::OsError> for PlatformError` was already deleted
// from §14.1 for exactly this reason — the winit precedent. The shipped code
// instead wraps `taffy::TaffyError` internally via `format!("{e:?}")` into
// `LayoutError::Taffy(String)`.
//
// So the guard is INVERTED into a boundary assertion: it scans
// `openapp-layout/src` and FAILS if any `impl From<taffy::TaffyError> for
// LayoutError` ever reappears. It is GREEN today (the impl is absent) and
// goes RED only if someone re-introduces the forbidden foreign-type leak.
#[test]
fn layout_error_has_no_from_taffy_error_impl_q38_boundary() {
    let dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut found = false;
    fn visit(path: &std::path::Path, found: &mut bool) {
        if *found {
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                visit(&p, found);
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                let raw = fs::read_to_string(&p).unwrap_or_default();
                let lexed =
                    openapp_test_source::walk::lex(&raw).expect("source-presence input must lex");
                let cleaned: String = lexed
                    .without_comments()
                    .lines()
                    .collect::<Vec<_>>()
                    .join("\n");
                // Tolerate whitespace variations between tokens.
                let squashed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
                if squashed.contains("impl From < taffy :: TaffyError > for LayoutError")
                    || squashed.contains("impl From<taffy::TaffyError> for LayoutError")
                    || (squashed.contains("impl From")
                        && squashed.contains("taffy")
                        && squashed.contains("TaffyError")
                        && squashed.contains("for LayoutError"))
                {
                    *found = true;
                    return;
                }
            }
        }
    }
    visit(std::path::Path::new(&dir), &mut found);
    assert!(
        !found,
        "Q38 / ARCH §14.1 opening rule: `impl From<taffy::TaffyError> for \
         LayoutError` is FORBIDDEN (no foreign type in a public error enum's \
         conversion surface — cf. the deleted winit/PlatformError twin). A \
         taffy error must be wrapped internally via `format!(\"{{e:?}}\")` into \
         `LayoutError::Taffy(String)`, not via a `From` impl. Such an impl was \
         found in openapp-layout/src — remove it."
    );
}

// SPEC-RED (LEFT RED — truth-bomb): LayoutError is surfaced via
// `Result<_, LayoutError>` at the public API boundary — ARCH §14.1 L5620.
//
// ARCHITECTURE.md §14.1: "Public trait methods return `Result<_, XxxError>`."
// Today `LayoutError` is only re-exported from `lib.rs` (lib.rs:59) and never
// appears in a `Result<..>` signature anywhere in `openapp-layout`'s source,
// so the convention is not realised for the layout error type. This guard
// greens once any layout operation returns `Result<_, LayoutError>`.
//
// AP#10 DEFERRAL — DELIBERATELY LEFT RED, NOT silenced. Wiring a layout
// operation to return `Result<_, LayoutError>` is a separate integration
// task ("LayoutError-into-Result-signature integration") tracked under
// PHASE3_GAP_RESOLUTION arch-s14-error-handling:C21 as out-of-scope for the
// C2123 enum-shape build (BUILD UNIT C2123 covered only the
// LayoutEngine/ConstraintViolation variants + the Q38 boundary). This guard
// stays RED on disk as an honest truth-bomb until that integration lands; it
// is intentionally NOT `#[ignore]`d so the unmet convention remains visible.
#[test]
fn layout_error_used_in_a_result_signature() {
    let dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut found = false;
    let mut scanned = 0usize;
    fn visit(path: &std::path::Path, found: &mut bool, scanned: &mut usize) {
        if *found {
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                visit(&p, found, scanned);
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                let raw = fs::read_to_string(&p).unwrap_or_default();
                let lexed =
                    openapp_test_source::walk::lex(&raw).expect("source-presence input must lex");
                let cleaned: String = lexed
                    .without_comments()
                    .lines()
                    .collect::<Vec<_>>()
                    .join("\n");
                *scanned += 1;
                if cleaned.contains("Result<")
                    && cleaned.split("Result<").skip(1).any(|seg| {
                        let end = seg.find('>').unwrap_or(seg.len());
                        seg[..end].contains("LayoutError")
                    })
                {
                    *found = true;
                    return;
                }
            }
        }
    }
    visit(std::path::Path::new(&dir), &mut found, &mut scanned);
    assert!(
        found,
        "ARCH §14.1 L5392: errors must be surfaced via `Result<_, LayoutError>` \
         at the public API boundary, but no `Result<..LayoutError..>` signature \
         exists anywhere in openapp-layout/src (LayoutError is only re-exported). \
         Scanned {} files.",
        scanned
    );
}
