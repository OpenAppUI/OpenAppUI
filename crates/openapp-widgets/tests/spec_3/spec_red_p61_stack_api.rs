//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.1 p61-01.
//!
//! SOURCE-PRESENCE guard pinning the full spec'd public surface of the
//! documented-but-unbuilt z-layered `Stack` container widget
//! (`crates/openapp-widgets/src/stack.rs`, to be re-exported from
//! `crates/openapp-widgets/src/lib.rs` beside the other container widgets).
//!
//! # Why RED today
//! `WIDGETS.md` §16 (`docs/WIDGETS.md:654`) specs `Stack` — "Z-layered stack.
//! Children overlap, later children render on top," builder
//! `new`/`child`/`children`/`align`, **"Stable from v0.1"** — and lists it among
//! the 12 shipped Containers (`docs/WIDGETS.md:15`). But at base ref
//! `142b10c5` the widget is ABSENT:
//!   - `crates/openapp-widgets/src/stack.rs` DOES NOT EXIST (verified: `ls`
//!     of `crates/openapp-widgets/src/` has no `stack.rs`).
//!   - no `pub struct Stack` / `pub fn stack` anywhere under
//!     `crates/openapp-widgets/src/` (verified: `grep -rn 'struct Stack'
//!     crates/openapp-widgets/src/` is empty — the only `*Stack*` symbols in
//!     the tree are `InterceptionStack` (event interception) and devtools
//!     `StackSpec`/`SplitStack`, NOT the container widget).
//!   - no `pub use stack::` re-export in `crates/openapp-widgets/src/lib.rs`,
//!     and no `Stack` in the `openapp` umbrella prelude.
//! Despite the DECISIONS brief's "a spec_red guard references it" note, NO
//! existing `spec_red_*.rs` pins the `Stack` CONTAINER (the catalog guard
//! `spec_red_widgets-catalog-layout-containers.rs` covers Container/ScrollArea/
//! Toolbar only). This file is that missing guard.
//!
//! # Why SOURCE-PRESENCE, not BEHAVIORAL
//! The `Stack` type and its builders are ABSENT, so a compiling behavioral RED
//! is impossible: referencing `Stack::new()` in test code would be a COMPILE
//! error (E0433 unresolved import), NOT a right-reason runtime RED. Per the
//! ABSENT-API witness idiom (precedent:
//! `crates/openapp-widgets/tests/spec_red_p5_4_splitter_api.rs`,
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`),
//! this guard reads the target source as TEXT via `std::fs`, STRIPS comments
//! (so rustdoc MENTIONS of `stack` / `child` / `align` cannot false-green),
//! strips ALL whitespace (robust to rustfmt's no-space-around-punctuation
//! output + multiline trailing commas), and asserts the EXACT spec'd public
//! signatures are present. The file references no crate symbols (only `std::fs`
//! + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES today and FAILS today: the
//! read of the absent `stack.rs` is DEFENSIVE (`unwrap_or_default` → `""`, never
//! a `.expect()`/`panic!`), so each presence `assert!` fires at its OWN genuine
//! source-presence claim (`pub struct Stack` absent, `pub fn stack` absent, the
//! `pub use stack::` re-export absent) with a clear, gap-naming message — NOT a
//! compile/setup/missing-file panic. The genuine BEHAVIORAL acceptance gates — two
//! fixed-size children resolving to the SAME origin (overlap, not flowed) +
//! paint order == declaration order (later child's draw call lands after the
//! earlier one) — are SPECIFIED in card p61-01 as the execution-author
//! witness, authored AT EXECUTION once the type exists, NOT in this file.
//!
//! # Greens on
//! Card p61-01 building `Stack` to the WIDGETS.md §16 spec: `stack.rs` ships
//! the `pub struct Stack` with `new`/`child`/`children`/`align` builders, and
//! the re-export `pub use stack::{stack, Stack};` is added beside the other
//! container re-exports in `lib.rs`. The overlap mechanism is the established
//! `StructuralContainer` + `structural_placement` absolute-rect template
//! (Sidebar/SplitView/DisclosureGroup/Toolbar/FormDialog precedent;
//! `crates/openapp-widget/src/layout.rs` `TaffyStyleContribution::StructuralContainer`
//! @ ~:453, `Widget::structural_placement` @ `widget.rs:1385`): all children
//! stamped `position: Absolute` at the SAME content-box rect (aligned per
//! `align`), painted in `children()` declaration order by
//! `runtime.rs::paint_subtree` (@ ~:9947).
//!
//! # AP#18 revert-replay
//! Reverting the phase6.1 Stack wiring (deleting `stack.rs` / its re-export)
//! MUST re-RED this guard: with `stack.rs` gone the defensive read returns `""`
//! so the `pub struct Stack`/builder/free-fn assertions fail again; dropping the
//! `pub use stack::{stack, Stack};` line from `lib.rs` re-REDs the re-export
//! assertion. Per the EXECUTION behavioral observable (card p61-01), reverting
//! the `structural_placement` same-origin stamp makes the two fixed-size
//! children no longer share an origin — re-REDding that behavioral witness.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert
//! the assertions. It is a tracked intentional RED. Registry:
//! `docs/build/phase6.1-AppPrimitives/INDEX.md`.

use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/stack.rs` — the NEW file card
/// p61-01 creates. Absent at base ref.
fn stack_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("stack.rs")
}

/// Absolute path to `crates/openapp-widgets/src/lib.rs` (the re-export site).
fn widgets_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so
/// that rustdoc/comment MENTIONS of `stack` / `child` / `align` etc. cannot
/// false-green a signature-presence assertion. Deliberately simple — sufficient
/// for signature presence (the spec'd signatures carry no comment tokens).
/// Mirrors the stripper in `spec_red_p5_4_splitter_api.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for signature matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND to rustfmt's multiline trailing commas. Applied to BOTH
/// the source haystack and every needle. rustfmt emits NO space around
/// `(`/`<`/`:`, so hand-spaced needles never match a correctly-built file —
/// hence whitespace-free matching. Mirrors `spec_red_p5_4_splitter_api.rs`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read `stack.rs` as comment-stripped, fully-canonicalized text. Reads
/// DEFENSIVELY: an absent file (the greenfield case at base ref — `stack.rs`
/// does not exist yet) reads as `""` (NOT `.expect()`/`panic!`-ed), so each
/// individual presence `assert!` below lands at its OWN genuine source-presence
/// claim with a clear, gap-naming message — not a generic file-read panic. That
/// is the right-reason RED (mirrors `spec_red_p61_icon_widget_surface.rs`'s
/// `read_crate_src` → `unwrap_or_default`).
fn stack_canon() -> String {
    let path = stack_src_path();
    let raw = std::fs::read_to_string(&path).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read `lib.rs` as comment-stripped, fully-canonicalized text (defensive: an
/// absent file reads as `""` so the re-export assertion fails at its genuine
/// presence claim, not a read panic — though `lib.rs` exists today).
fn lib_canon() -> String {
    let raw = std::fs::read_to_string(widgets_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// SPEC-RED: the full spec'd public `Stack` surface is present in
/// `crates/openapp-widgets/src/stack.rs`.
///
/// Pins (after comment-stripping + ws-canonicalization), per
/// `docs/WIDGETS.md` §16 (`:654`):
/// - `pub struct Stack`
/// - `pub fn new() -> Self`
/// - `pub fn child(self, child: impl Widget) -> Self`
/// - `pub fn children(self, children: impl IntoIterator<Item = impl Widget>) -> Self`
/// - `pub fn align(self, align: Alignment) -> Self`   (openapp_geo::Alignment, P4.5 amendment A)
///
/// Each `align`/`child`/`children` assertion pins the load-bearing type token
/// (`Alignment` / `impl Widget` / `IntoIterator`), not just the method name, so
/// a wrong-typed builder cannot false-green.
#[test]
fn stack_public_builder_surface_present() {
    let code = stack_canon();

    assert!(
        code.contains(&canon("pub struct Stack")),
        "phase6.1 p61-01: stack.rs must declare `pub struct Stack` \
         (WIDGETS.md §16 :654; gap = no `pub struct Stack` anywhere under \
         crates/openapp-widgets/src at base ref 142b10c5)"
    );

    // Constructor.
    assert!(
        code.contains(&canon("pub fn new() -> Self")),
        "phase6.1 p61-01: Stack must expose `pub fn new() -> Self` (WIDGETS.md §16 :664)"
    );

    // `child` builder — takes `impl Widget`, consumes + returns Self.
    assert!(
        code.contains(&canon("pub fn child(")) && code.contains(&canon("impl Widget) -> Self")),
        "phase6.1 p61-01: Stack must expose `pub fn child(self, child: impl Widget) -> Self` \
         (WIDGETS.md §16 :665)"
    );

    // `children` builder — takes `impl IntoIterator<Item = impl Widget>`.
    assert!(
        code.contains(&canon("pub fn children("))
            && code.contains(&canon("impl IntoIterator<Item=impl Widget>"))
            && code.contains(&canon(") -> Self")),
        "phase6.1 p61-01: Stack must expose \
         `pub fn children(self, children: impl IntoIterator<Item = impl Widget>) -> Self` \
         (WIDGETS.md §16 :666)"
    );

    // `align` builder — takes the canonical openapp_geo::Alignment
    // (`crates/openapp-geo/src/alignment.rs:42`, re-export `Alignment`).
    assert!(
        code.contains(&canon("pub fn align(")) && code.contains(&canon(": Alignment) -> Self")),
        "phase6.1 p61-01: Stack must expose `pub fn align(self, align: Alignment) -> Self` \
         (WIDGETS.md §16 :667; openapp_geo::Alignment per P4.5 amendment A — \
         crates/openapp-geo/src/alignment.rs:42)"
    );
}

/// SPEC-RED: the lowercase free-fn constructor `stack(...)` (house convention,
/// mirrors `split_view`/`container`/`column`/`row`) is present in `stack.rs`
/// AND the type + free-fn are re-exported from `lib.rs` beside the other
/// container widgets, so users see `openapp_widgets::{stack, Stack}` (the
/// umbrella `openapp::Stack` lights up via this re-export).
#[test]
fn stack_free_fn_and_reexport_present() {
    let code = stack_canon();

    // The free-fn constructor in stack.rs, returning Stack (NOT Self — it is a
    // free function, so the return-type token pins it distinctly from `new`).
    assert!(
        code.contains(&canon("pub fn stack(")) && code.contains(&canon("-> Stack")),
        "phase6.1 p61-01: stack.rs must expose the free-fn `pub fn stack() -> Stack` \
         (house convention, mirrors `split_view` at sidebar.rs, `container`/`column`/`row`)"
    );

    // The crate-root re-export beside the other containers.
    let lib_code = lib_canon();
    assert!(
        lib_code.contains(&canon("pub use stack::")) && lib_code.contains("Stack"),
        "phase6.1 p61-01: lib.rs must re-export the Stack surface, e.g. \
         `pub use stack::{{stack, Stack}};` beside the existing container re-exports \
         (`pub use column::{{column, Column}};`, `pub use row::{{row, Row}};`)"
    );
}
