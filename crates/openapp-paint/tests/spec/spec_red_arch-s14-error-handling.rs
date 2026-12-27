//! HARD-RED architecture-conformance guards for the
//! `arch-s14-error-handling` audit chunk (ARCHITECTURE.md §14.1 Error
//! Handling), paint-crate findings.
//!
//! Each test pins a DOCUMENTED-but-missing `PaintError` feature on
//! `openapp-paint`. ARCHITECTURE.md §14.1 (L5483-5492, `#[non_exhaustive]`)
//! now documents `SurfaceCreation` + `ImageDecode` as the SHIPPED P0
//! variants, and annotates `InvalidFont(String)` // Phase 2 (text) and
//! `ShaderCompilation(String)` // Phase 7 (GPU backend) as DEFERRED,
//! forward-looking end-state variants gated by `#[non_exhaustive]`. These
//! guards therefore pin DEFERRED variants at their documented phases (per
//! AP#10), not Phase 0 features. They are written as SOURCE-PRESENCE
//! checks: they read `src/error.rs` via `CARGO_MANIFEST_DIR` and assert
//! the spec'd variant/signature substring is present. They COMPILE
//! today, FAIL today (the variants are absent), and turn GREEN when the
//! deferred variant lands per `docs/ARCHITECTURE.md` §14.1.
//!
//! Source-presence (rather than a call into the missing variant) is used
//! because the spec'd symbols are ABSENT — constructing
//! `PaintError::InvalidFont(..)` in a compiling test is impossible while
//! the variant does not exist, and a non-compiling test is forbidden (it
//! would break the whole crate's test build).

use std::fs;

/// Read a file relative to this crate's manifest dir (`crates/openapp-paint`).
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Strip Rust line + block comments so substring checks match only real
/// source (the doc-comment on the enum already mentions `taffy::TaffyError`
/// etc. — for paint this is defensive but keeps all S14 tests uniform).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// SPEC-RED [Phase 2]: PaintError::InvalidFont(String) variant — ARCH §14.1
// L5489 (DEFERRED // Phase 2 (text))
//
// ARCHITECTURE.md §14.1 (L5483-5492) declares `PaintError` `#[non_exhaustive]`
// with `SurfaceCreation` + `ImageDecode` as the SHIPPED P0 variants, and:
//     // Deferred (forward-looking end-state, gated by `#[non_exhaustive]`):
//     InvalidFont(String),        // Phase 2 (text)
// i.e. `InvalidFont` is a DEFERRED Phase 2 (text) variant, not a Phase 0
// feature. The current enum (src/error.rs) correctly has only
// `SurfaceCreation` and `ImageDecode` for P0. This guard reads the source
// (comments stripped) and requires the `InvalidFont(String)` variant to be
// declared; it stays RED until Phase 2 (text) lands the variant, then greens.
#[test]
fn paint_error_has_invalid_font_variant() {
    let src = strip_comments(&read_src("src/error.rs"));
    assert!(
        src.contains("InvalidFont(String)") || src.contains("InvalidFont (String)"),
        "ARCH §14.1 L5489 [Phase 2 (text), DEFERRED]: PaintError must declare an \
         `InvalidFont(String)` variant; src/error.rs does not contain it (expected \
         absent until Phase 2).\nVariants present in source:\n{}",
        src
    );
}

// SPEC-RED [Phase 7]: PaintError::ShaderCompilation(String) variant — ARCH
// §14.1 L5490 (DEFERRED // Phase 7 (GPU backend; v0.1 painter is softbuffer raster))
//
// ARCHITECTURE.md §14.1 (L5483-5492) annotates `ShaderCompilation(String)` as
// a DEFERRED Phase 7 variant, gated by `#[non_exhaustive]`:
//     // Deferred (forward-looking end-state, gated by `#[non_exhaustive]`):
//     ShaderCompilation(String),  // Phase 7 (GPU backend; v0.1 painter is softbuffer raster)
// The v0.1 painter is softbuffer raster, so this variant is correctly absent
// from the P0 enum (src/error.rs has only `SurfaceCreation` and `ImageDecode`).
// This guard stays RED until the Phase 7 GPU backend lands the variant.
#[test]
fn paint_error_has_shader_compilation_variant() {
    let src = strip_comments(&read_src("src/error.rs"));
    assert!(
        src.contains("ShaderCompilation(String)") || src.contains("ShaderCompilation (String)"),
        "ARCH §14.1 L5490 [Phase 7 (GPU backend), DEFERRED]: PaintError must declare \
         a `ShaderCompilation(String)` variant; src/error.rs does not contain it \
         (expected absent until Phase 7; v0.1 painter is softbuffer raster).\n\
         Source (comments stripped):\n{}",
        src
    );
}

// SPEC-RED: PaintError is surfaced via `Result<_, PaintError>` at the public
// API boundary — ARCH §14.1 L5392
//
// ARCHITECTURE.md §14.1: "Public trait methods return `Result<_, XxxError>`"
// — errors are surfaced via Result, not panics. Today `PaintError` is only
// re-exported from `lib.rs` (lib.rs:31) and never appears in a `Result<..>`
// signature anywhere in `openapp-paint`'s source, so the convention is not
// actually realised for the paint error type. This guard greens once any
// paint operation returns `Result<_, PaintError>`.
#[test]
fn paint_error_used_in_a_result_signature() {
    let dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut found = false;
    let mut scanned = Vec::new();
    fn visit(path: &std::path::Path, found: &mut bool, scanned: &mut Vec<String>) {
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
                // Strip comments inline to avoid matching the doc-comment.
                let lexed =
                    openapp_test_source::walk::lex(&raw).expect("source-presence input must lex");
                let cleaned: String = lexed
                    .without_comments()
                    .lines()
                    .collect::<Vec<_>>()
                    .join("\n");
                scanned.push(p.display().to_string());
                if cleaned.contains("Result<")
                    && cleaned.contains("PaintError")
                    && cleaned.split("Result<").skip(1).any(|seg| {
                        let end = seg.find('>').unwrap_or(seg.len());
                        seg[..end].contains("PaintError")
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
        "ARCH §14.1 L5392: errors must be surfaced via `Result<_, PaintError>` \
         at the public API boundary, but no `Result<..PaintError..>` signature \
         exists anywhere in openapp-paint/src (PaintError is only re-exported). \
         Scanned {} files.",
        scanned.len()
    );
}
