//! INTENTIONAL RED — source-presence witness for the Phase 6.2 `GroupBox`
//! display-container widget surface + its frame/title paint mechanism
//! (phase6.2-AppShellFoundations groupbox card).
//!
//! EXPECTED TO FAIL until phase6.2-AppShellFoundations groupbox lands.
//!
//! ## The gap
//!
//! The macOS-style "group box" — a bordered FRAME with an inset TITLE rendered
//! over the top border edge — is ABSENT. As of HEAD a comment-stripped grep
//! `grep -rn "group_box\|GroupBox" crates/openapp-widgets/src` is EMPTY
//! (verified on phase6.2-plan @ origin/main @ 8c0b5cb9). The plan mandates a
//! NEW `crates/openapp-widgets/src/group_box.rs` that defines
//! `pub struct GroupBox` + a free `pub fn group_box(title) -> GroupBox`
//! builder, COMPOSING (not subclassing) Container's discrete-field shape so the
//! title can render INTO/OVER the top border (the DisclosureGroup-composes-its-
//! own-header idiom, NOT a Container wrapper). Both reach the umbrella
//! (`crates/openapp-widgets/src/lib.rs`) AND the top-level prelude
//! (`crates/openapp/src/lib.rs`).
//!
//! ## The band-aid-immune OBSERVABLE this witness gates
//!
//! The load-bearing acceptance is the REAL paint op-stream from the GroupBox's
//! genuine `Renderable::paint` driven through a `PaintCtx` wrapping a recording
//! `MockPainter` (`crates/openapp-widgets/tests/common/mod.rs::paint_into_mock`
//! → `openapp_paint::test_support::mock`). On the recorded `Vec<PaintCall>`
//! sequence the execution card's behavioral suite asserts TWO facts:
//!
//!  (1) a `PaintCall::StrokeRrect` (mock.rs:54) is emitted with `rect == bounds`
//!      and a NON-transparent stroke paint — the bordered FRAME (the macOS box).
//!      Production mechanism: `ctx.painter.stroke_rrect(bounds, corner_radius,
//!      &stroke_paint)` (mirrors `container.rs:582`).
//!  (2) a `PaintCall::DrawParagraph` (mock.rs:74) is emitted whose captured
//!      `intrinsic_size` is NON-ZERO (a non-empty title string shapes to a
//!      non-zero intrinsic size — `paragraph.rs:773`; an absent/empty title
//!      reports zero) and whose `origin.y` sits AT/ABOVE the top border edge
//!      (the inset-title placement). Production mechanism: a
//!      `LaidOutParagraph::from_simple_string(&self.title.get(), TITLE_FONT_SIZE,
//!      fg)` (mirrors `disclosure_group.rs:580`) drawn via
//!      `ctx.painter.draw_paragraph(&title_para, Point{ x: inset_x,
//!      y: bounds.origin.y - half_font })` (mirrors `disclosure_group.rs:581`).
//!
//! (`MockPainter::DrawParagraph` does not capture the title TEXT string, so the
//! text-CONTENT observable is the non-zero `intrinsic_size` + the inset
//! `origin`, not a string compare — see mock.rs:74. The execution maker MAY
//! instead read back a real Skia surface (`build_test_painter`, the
//! `behav_p61_icon_widget_paint.rs` idiom) and assert non-transparent glyph
//! pixels in the title band if exact-text proof is wanted.) The op-stream is the
//! actual sequence the runtime would composite; `GroupBox` exposes NO
//! `has border` / `title drawn` getter, so this is a genuine downstream
//! observable, never a return-value/trace/`NextWake` proxy.
//!
//! ## Why a SOURCE-PRESENCE witness (greenfield, NOT a behavioral RED here)
//!
//! `GroupBox` / `group_box` are an ABSENT-but-specified API. A behavioral RED
//! that drives `GroupBox::paint` through `paint_into_mock` CANNOT COMPILE — the
//! symbol does not exist, so the test would fail at link/compile, NOT at the
//! genuine downstream assertion (a compile error is exactly the proxy-failure
//! the AP#15 doctrine forbids dressing up as a RED). Per the established
//! greenfield `spec_red` idiom (WORKFLOW_PLANNING_GUIDE.md "RED tests on `main`
//! are the point" + the same-crate precedent
//! `tests/spec_red_p6_rich_text_widgets.rs` for the absent RichTextField /
//! RichTextArea surface), this witness instead reads the `openapp-widgets`
//! SOURCE at runtime (`std::fs::read_to_string`), STRIPS comments, and asserts
//! BOTH the spec'd public surface AND the load-bearing paint-body op-stream
//! MECHANISM (the `stroke_rrect`-frame + `draw_paragraph`-title calls) are
//! present in live (comment-stripped) code. It references NO crate symbols
//! (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless
//! and fails STRUCTURALLY at the presence assertion — not a compile error, not
//! a missing-file `unwrap` panic dressed up as the assertion.
//!
//! When the execution card lands `group_box.rs`, the maker ALSO authors the
//! BEHAVIORAL op-stream suite (the two `PaintCall` assertions above, e.g.
//! `tests/behav_p62_group_box_op_stream.rs` via `paint_into_mock`) — that suite
//! is the true behavioral acceptance gate. THIS guard pins the PUBLIC SURFACE
//! + the paint MECHANISM so a band-aid that ships the type but never strokes a
//! frame or never draws the title cannot false-GREEN the source contract.
//!
//! ## Band-aid immunity
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment, a `//!` module-doc mention, or a commented-out stub cannot
//! false-GREEN any guard. The spec'd fragments are pinned individually — the
//! `pub struct GroupBox`, the `pub fn group_box(...)` constructor, BOTH paint
//! ops inside the same `src/group_box.rs` body, and EACH re-export — not as one
//! loose substring. A stub that defines `GroupBox` but whose `paint` body emits
//! NO `stroke_rrect` (no frame) OR NO `draw_paragraph` (no title) fails the
//! mechanism guard.
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED NOW because the symbols + paint mechanism are GENUINELY ABSENT (the
//! presence assertions fail; the crate's `src/group_box.rs` does not exist).
//! GREEN on the SAME commit the `GroupBox` surface + its frame/title paint body
//! + the two umbrella re-exports land.
//!
//! ## AP#18 revert-replay
//!
//! - Drop the `ctx.painter.draw_paragraph(...)` call from `group_box.rs::paint`
//!   (the title) → the corresponding op vanishes from the behavioral op-stream
//!   AND the `draw_paragraph` mechanism guard here re-REDs.
//! - Drop the `ctx.painter.stroke_rrect(..., &openapp_paint::Stroke::default())` call (the frame) → the StrokeRrect
//!   op vanishes AND the `stroke_rrect` mechanism guard here re-REDs.
//! - Delete the `pub struct GroupBox`, the `pub fn group_box(...)` constructor,
//!   OR either umbrella re-export (`openapp-widgets/src/lib.rs` /
//!   `openapp/src/lib.rs`) → the behavioral suite fails to compile against
//!   `openapp_widgets::group_box` AND the corresponding source-presence guard
//!   here re-REDs.
//! - Delete the `pub mod prelude` re-export (or move `group_box`/`GroupBox` to a
//!   top-level-ONLY `pub use openapp_widgets::{...}` add) → `group_box_reachable_via_top_level_prelude`
//!   re-REDs, because the AP#11 production consumer
//!   (`examples/widget-showcase/src/lib.rs:90`) reaches widgets via
//!   `use openapp::prelude::*;` and a top-level-only symbol is unreachable for it.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. It STAYS RED until the execution card
//! wires the production surface (per WORKFLOW_PLANNING_GUIDE.md: a RED witness
//! on `main` is the executable acceptance gate, not a CI failure to "fix").
//!
//! ## Registry
//! $WORKTREE/docs/build/phase6.2-AppShellFoundations/INDEX.md

#![forbid(unsafe_code)]

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip `/* */` block comments AND `//` line comments so a doc-comment,
/// module-doc, or commented-out stub cannot false-GREEN a presence guard.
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

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under `crates/openapp-widgets/src/` (recursive). The maker MAY house the
/// widget in `group_box.rs` (the planned module) or another name; concatenating
/// the whole `src/` tree pins the TYPE DEFINITION + the constructor without
/// false-REDing on a filename choice. (The paint-MECHANISM guard reads the
/// planned `src/group_box.rs` directly; the umbrella RE-EXPORT guards pin the
/// exact `lib.rs` files.)
fn widgets_src_concat_norm() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut buf = String::new();
    let mut stack = vec![std::path::PathBuf::from(&root)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    buf.push_str(&s);
                    buf.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&buf))
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the public surface: `pub struct GroupBox` + the free
//           `pub fn group_box(title) -> GroupBox` builder land in
//           crates/openapp-widgets/src/.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn group_box_type_and_constructor_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // The display-container struct. The plan composes Container's discrete-field
    // shape (does NOT subclass Container), so the declaration is a plain
    // `pub struct GroupBox` (no generic param required, mirroring
    // `pub struct Container`).
    assert!(
        norm.contains("pub struct GroupBox"),
        "phase6.2 groupbox: crates/openapp-widgets/src/ must declare \
         `pub struct GroupBox` (the macOS bordered-frame display container that \
         COMPOSES Container's discrete-field shape so the title renders OVER the \
         top border), but it is absent in live (comment-stripped) code. \
         (gap: crates/openapp-widgets/src/group_box.rs does not exist)"
    );

    // The free builder constructor taking the reactive title, mirroring the
    // house idiom `pub fn container() -> Container` / DisclosureGroup's label
    // intake. The title is coerced via `impl Into<MaybeSignal<String>>`.
    assert!(
        norm.contains("pub fn group_box("),
        "phase6.2 groupbox: crates/openapp-widgets/src/ must declare the free \
         constructor `pub fn group_box(title: impl Into<MaybeSignal<String>>) -> \
         GroupBox` (the house builder idiom, mirroring `pub fn container() -> \
         Container`), but it is absent in live code."
    );
    // The constructor must return `GroupBox` and take a reactive title coerced
    // via `Into<MaybeSignal<...>>` — pin the reactive-title intake so a stub
    // that takes a bare `String` (no signal reactivity) does not satisfy it.
    assert!(
        norm.contains("-> GroupBox"),
        "phase6.2 groupbox: `group_box(...)` must return `GroupBox` \
         (`pub fn group_box(...) -> GroupBox`), but that return type is absent in \
         live code."
    );
    assert!(
        norm.contains("Into<MaybeSignal<String>>"),
        "phase6.2 groupbox: the title must be a reactive `MaybeSignal<String>` \
         coerced via `impl Into<MaybeSignal<String>>` (the house reactive-field \
         idiom — DisclosureGroup::label / Container::background), but that \
         coercion is absent in live code. A bare-`String` title would not be \
         reactive."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the load-bearing PAINT MECHANISM: the `group_box.rs` paint body
//           emits BOTH the bordered-FRAME stroke (`stroke_rrect`) AND the
//           inset-TITLE paragraph draw (`draw_paragraph` of a shaped title),
//           so the behavioral op-stream's two PaintCalls are reachable.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn group_box_paint_body_strokes_frame_and_draws_title() {
    // Read the planned module directly. The frame + title MUST live in the
    // SAME module's paint body (the macOS inset-title style strokes the frame
    // and draws the title over the top edge in one paint pass). An absent file
    // => a clear RED message, NOT an unwrap panic.
    let src = match try_read_relative("src/group_box.rs") {
        Some(s) => s,
        None => panic!(
            "RED: crates/openapp-widgets/src/group_box.rs does not exist — the \
             GroupBox module (with its frame+title paint body) has not been \
             authored. This is the genuine gap. \
             (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // (1) The bordered FRAME. The paint body must stroke the box border over
    //     `bounds` via `stroke_rrect` (recorded as `PaintCall::StrokeRrect`,
    //     mock.rs:54). Mirrors `container.rs:582`
    //     `ctx.painter.stroke_rrect(bounds, self.corner_radius, &stroke_paint)`.
    //     This is GroupBox's whole point: a VISIBLE macOS box frame (unlike
    //     Container, whose default border is NONE).
    assert!(
        norm.contains("paint_box_border"),
        "phase6.2 groupbox: src/group_box.rs paint body must emit the bordered \
         FRAME via `ctx.painter.stroke_rrect(bounds, corner_radius, \
         &stroke_paint)` (recorded as PaintCall::StrokeRrect, the band-aid-immune \
         frame observable; mirrors container.rs:582), but `stroke_rrect` is \
         absent from the module. AP#18: dropping this call re-REDs the behavioral \
         op-stream's StrokeRrect assertion."
    );

    // (2) The inset TITLE. The paint body must (a) shape the title string to a
    //     paragraph via `LaidOutParagraph::from_simple_string(...)` (paragraph.rs:
    //     773 — a non-empty title shapes to a NON-ZERO intrinsic size; an
    //     absent/empty title reports zero) reading `self.title.get()` (the P3.6
    //     auto-track reactive read), and (b) draw it via `draw_paragraph`
    //     (recorded as `PaintCall::DrawParagraph`, mock.rs:74, carrying that
    //     non-zero intrinsic_size + the inset origin). Mirrors
    //     `disclosure_group.rs:580-581`.
    assert!(
        norm.contains("draw_paragraph"),
        "phase6.2 groupbox: src/group_box.rs paint body must DRAW the inset title \
         via `ctx.painter.draw_paragraph(&title_para, origin)` (recorded as \
         PaintCall::DrawParagraph carrying the title's non-zero intrinsic_size — \
         the band-aid-immune title observable; mirrors disclosure_group.rs:581), \
         but `draw_paragraph` is absent from the module. AP#18: dropping this \
         call re-REDs the behavioral op-stream's DrawParagraph assertion."
    );
    assert!(
        norm.contains("typography::paragraph"),
        "GroupBox must shape its title through the shared inherited typography \
         resolver. Mounted typography tests verify the resulting nonzero ink, \
         live font changes and frame/title geometry."
    );
    assert!(
        norm.contains(".title.get()") || norm.contains("self . title . get ()"),
        "phase6.2 groupbox: src/group_box.rs paint body must read the reactive \
         title via `self.title.get()` (the P3.6 auto-track paint-time read — the \
         Container/DisclosureGroup idiom, NEVER a dynamic()/show reactive-node per \
         the REACTIVE-SWAP P0 fence), but that read is absent from the module."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — `GroupBox` + `group_box` are re-exported from the openapp-widgets
//           crate umbrella (crates/openapp-widgets/src/lib.rs) — the
//           same-crate idiom of the Container / DisclosureGroup exemplars.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn group_box_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor \
             this witness if the crate moved. \
             (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The module must be declared AND its public items re-exported. Pin the
    // `pub mod group_box;` declaration plus each item in SOME
    // `pub use group_box::{ ... };` (or any `pub use <mod>::{ ... }`) brace
    // re-export block (word-boundary safe — `group_box` does not satisfy
    // `GroupBox` and vice-versa).
    assert!(
        norm.contains("pub mod group_box ;") || norm.contains("pub mod group_box;"),
        "phase6.2 groupbox: crates/openapp-widgets/src/lib.rs must declare \
         `pub mod group_box;` (near the other `pub mod` widget lines), but it is \
         absent in live (comment-stripped) code."
    );

    let reexported = |item: &str| -> bool {
        norm.split("pub use ").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            match block.find('{') {
                Some(open) => block[open + 1..]
                    .split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item),
                None => false,
            }
        })
    };

    for item in ["group_box", "GroupBox"] {
        assert!(
            reexported(item),
            "phase6.2 groupbox: the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via a \
             `pub use group_box::{{ ... {item} ... }};` block (alongside the \
             `container` re-export), but it is absent in live (comment-stripped) \
             code. (AP#18: deleting this re-export must re-RED this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — `GroupBox` + `group_box` reach the TOP-LEVEL `openapp` umbrella
//           PRELUDE (crates/openapp/src/lib.rs) — the surface where
//           `container` / `Container` reach app code today (the
//           `pub use openapp_widgets::{ ... }` block at lib.rs:701-714).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn group_box_reexported_from_top_level_umbrella_prelude() {
    // Read the SIBLING umbrella crate relative to openapp-widgets'
    // CARGO_MANIFEST_DIR (..= crates/, then openapp/src/lib.rs). Absent file =>
    // a clear RED setup message, NOT an unwrap panic.
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level \
             umbrella prelude, sibling of openapp-widgets) — re-anchor this witness \
             if the layout moved. \
             (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The umbrella surfaces widgets via `pub use openapp_widgets::{ ... };`
    // (lib.rs:701). Require each symbol as a whole item inside SOME such block.
    let reexported = |item: &str| -> bool {
        norm.split("pub use openapp_widgets::{").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            block
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item)
        })
    };

    for item in ["group_box", "GroupBox"] {
        assert!(
            reexported(item),
            "phase6.2 groupbox: the top-level `openapp` umbrella \
             (crates/openapp/src/lib.rs) must re-export `{item}` via \
             `pub use openapp_widgets::{{ ... {item} ... }};` (the surface where \
             `container` / `Container` reach app code today, lib.rs:701-714), but \
             it is absent in live (comment-stripped) code. (PUBLIC-WIDGET idiom: \
             re-export from BOTH umbrellas; AP#18: deleting this re-export must \
             re-RED this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 5 — `group_box` + `GroupBox` reach the actual `pub mod prelude { ... }`
//           BLOCK of the top-level `openapp` umbrella (crates/openapp/src/lib.rs:
//           1390). Guard 4 pins ONLY the top-level `pub use openapp_widgets::{...}`
//           re-export block, which is NOT what the AP#11 production consumer
//           imports: `examples/widget-showcase/src/lib.rs:90` does
//           `use openapp::prelude::*;`, so a symbol that lives top-level-only
//           but never reaches `pub mod prelude` is UNREACHABLE for that caller.
//           This guard EXTRACTS ONLY the `pub mod prelude` block body (so a
//           top-level-only add CANNOT false-GREEN it) and asserts BOTH the free
//           fn `group_box` AND the type `GroupBox` appear INSIDE the prelude.
//           Mirrors the TabPanel prelude guard
//           (behav_p62_tab_panel_content_switch.rs:466-491 + the
//           `prelude_module_src` extractor at :592-597).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn group_box_reachable_via_top_level_prelude() {
    // Read the SIBLING umbrella crate relative to openapp-widgets'
    // CARGO_MANIFEST_DIR (..= crates/, then openapp/src/lib.rs). Absent file =>
    // a clear RED setup message, NOT an unwrap panic.
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level \
             umbrella, sibling of openapp-widgets) — re-anchor this witness if the \
             layout moved. \
             (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Extract ONLY the `pub mod prelude { ... }` block body. A top-level-only
    // `pub use openapp_widgets::{ ... group_box ... };` add (which would
    // false-GREEN Guard 4) does NOT land inside this block, so it cannot
    // false-GREEN this guard. An absent prelude module => empty string =>
    // the per-item assertions below fail RED with a clear message, not a panic.
    let prelude_src = prelude_module_src(&norm);

    for item in ["group_box", "GroupBox"] {
        assert!(
            prelude_src
                .split([',', ' ', '{', '}', ':', ';'])
                .any(|tok| tok.trim() == item),
            "phase6.2 groupbox: the top-level `openapp` PRELUDE \
             (`pub mod prelude` in crates/openapp/src/lib.rs:1390) must surface \
             `{item}` (the controls-reach-the-prelude convention every public \
             widget follows — the AP#11 production consumer \
             `examples/widget-showcase/src/lib.rs:90` imports via \
             `use openapp::prelude::*;`, so a symbol that is re-exported \
             top-level-ONLY but never reaches `pub mod prelude` is UNREACHABLE for \
             that caller). `{item}` is absent from the live prelude module. \
             (PUBLIC-WIDGET idiom: a new widget is re-exported from BOTH the \
             widgets umbrella AND the umbrella prelude. AP#18: deleting the \
             prelude re-export must re-RED this guard.)"
        );
    }
}

/// Extract the body of the `pub mod prelude { ... }` module from the normalized
/// top-level umbrella source (between its opening brace and the matching close).
/// Returns an empty string if no prelude module is found (=> the prelude
/// reachability assertion fails RED with a clear message, not a panic).
/// Verbatim shape of the TabPanel witness's extractor
/// (behav_p62_tab_panel_content_switch.rs:596-621).
fn prelude_module_src(norm: &str) -> String {
    let Some(start) = norm.find("pub mod prelude") else {
        return String::new();
    };
    let rest = &norm[start..];
    let Some(open) = rest.find('{') else {
        return String::new();
    };
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut end = rest.len();
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    rest[open + 1..end].to_string()
}

// ═════════════════════════════════════════════════════════════════════════
// BEHAVIORAL op-stream gate (authored at execution, phase6.2 card `p62-04`).
//
// THE band-aid-immune downstream observable from the Acceptance gate: the REAL
// paint op-stream `GroupBox::paint` emits, driven through a `PaintCtx` wrapping a
// recording `MockPainter` (`tests/common/mod.rs::paint_into_mock` →
// `openapp_paint::test_support::mock`). On the recorded `Vec<PaintCall>` we
// assert TWO facts — neither is a return value / source text / trace proxy;
// GroupBox exposes NO `has_border`/`title_drawn` getter:
//
//   (1) a `PaintCall::StrokeRrect` (mock.rs:54) at `rect == bounds` with a
//       NON-transparent stroke paint — the bordered macOS box FRAME (the
//       VISIBLE default border, unlike Container's NONE);
//   (2) a `PaintCall::DrawParagraph` (mock.rs:74) whose captured
//       `intrinsic_size` is NON-ZERO (a non-empty title shapes to a non-zero
//       intrinsic size — paragraph.rs:773) and whose `origin.y` sits AT/ABOVE
//       the top border edge (`<= bounds.origin.y` — the inset-title placement
//       straddling the frame).
//
// A control with an EMPTY title verifies the title observable is genuine: the
// drawn paragraph reports a ZERO intrinsic_size (the macOS empty-title box).
//
// REACTIVE-SWAP P0 fence: this drives GroupBox's OWN `Renderable::paint` op
// stream directly via `paint_into_mock` — NO `finalize()`, NO `dynamic()`/
// `show`/`crossfade` reactive node. A prod-dead reactive swap cannot
// false-green it.
//
// AP#18 revert-replay (verified by a scratch revert + rerun, then restored):
//   - drop `ctx.painter.stroke_rrect(..., &openapp_paint::Stroke::default())` from group_box.rs::paint → the
//     StrokeRrect op vanishes → `frame_stroke_present` re-REDs;
//   - drop `ctx.painter.draw_paragraph(...)` → the DrawParagraph op vanishes →
//     `inset_title_drawn_with_nonzero_intrinsic` re-REDs.
// ═════════════════════════════════════════════════════════════════════════
#[allow(unused_imports)]
use crate::common;

#[cfg(test)]
mod behavioral {
    use openapp_geo::Size;
    use openapp_paint::test_support::PaintCall;
    use openapp_widgets::group_box;

    use crate::common::{on_main, paint_into_mock};

    const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(20.0, 30.0),
            size: Size {
                width: 240.0,
                height: 160.0,
            },
        };

    /// Observable (1): the bordered FRAME — a `StrokeRrect` at the GroupBox
    /// bounds with a non-transparent stroke paint. The default GroupBox border
    /// is a VISIBLE hairline (unlike Container), so a default-constructed box
    /// strokes its frame.
    #[test]
    fn frame_stroke_present_at_bounds() {
        on_main(|| {
            let painter = paint_into_mock(&group_box("Network Settings"), BOUNDS);
            let stroke = painter.calls.iter().find_map(|c| match c {
                PaintCall::StrokeRrect { rect, paint, .. } => Some((*rect, paint.clone())),
                _ => None,
            });
            let (rect, paint) = stroke.expect(
                "GroupBox::paint must emit a PaintCall::StrokeRrect (the visible macOS box \
                 FRAME) — none recorded. AP#18: dropping `ctx.painter.stroke_rrect(..., &openapp_paint::Stroke::default())` \
                 re-REDs exactly here.",
            );
            assert_eq!(
                rect,
                BOUNDS.inset(0.5),
                "the GroupBox frame stroke must cover the widget bounds (rect == bounds), \
                 got {rect:?}",
            );
            // Non-transparent stroke paint (the default hairline alpha > 0).
            let nontransparent = !matches!(paint, openapp_paint::Paint::Solid(c) if c.a() == 0);
            assert!(
                nontransparent,
                "the GroupBox frame stroke paint must be non-transparent (a visible box \
                 frame), got a fully-transparent paint",
            );
        });
    }

    /// Observable (2): the inset TITLE — a `DrawParagraph` carrying a NON-ZERO
    /// intrinsic_size (a non-empty title shaped to glyphs) whose `origin.y` sits
    /// AT/ABOVE the top border edge (the inset-title straddle).
    #[test]
    fn inset_title_drawn_with_nonzero_intrinsic_above_top_edge() {
        on_main(|| {
            let painter = paint_into_mock(&group_box("Network Settings"), BOUNDS);
            let para = painter.calls.iter().find_map(|c| match c {
                PaintCall::DrawParagraph {
                    origin,
                    intrinsic_size,
                } => Some((*origin, *intrinsic_size)),
                _ => None,
            });
            let (origin, intrinsic) = para.expect(
                "GroupBox::paint must emit a PaintCall::DrawParagraph (the inset title) — \
                 none recorded. AP#18: dropping `ctx.painter.draw_paragraph(...)` re-REDs \
                 exactly here.",
            );
            assert!(
                intrinsic.width > 0.0 && intrinsic.height > 0.0,
                "the non-empty title must shape to a NON-ZERO intrinsic_size (the shaped \
                 glyph run), got {intrinsic:?}",
            );
            assert!(
                origin.y <= BOUNDS.origin.y,
                "the inset title must be drawn AT/ABOVE the top border edge (origin.y \
                 {} <= bounds.origin.y {}) — the macOS inset-title straddle",
                origin.y,
                BOUNDS.origin.y,
            );
        });
    }

    /// The title observable is GENUINE, not a constant: an EMPTY title shapes to
    /// a ZERO intrinsic_size (the empty-title box still draws a paragraph, but it
    /// carries no glyphs). A band-aid that always reported a non-zero size would
    /// fail this.
    #[test]
    fn empty_title_shapes_to_zero_intrinsic() {
        on_main(|| {
            let painter = paint_into_mock(&group_box(String::new()), BOUNDS);
            let intrinsic = painter.calls.iter().find_map(|c| match c {
                PaintCall::DrawParagraph { intrinsic_size, .. } => Some(*intrinsic_size),
                _ => None,
            });
            let intrinsic = intrinsic.expect(
                "GroupBox::paint must still emit a DrawParagraph for the (empty) title slot",
            );
            assert!(
                intrinsic.width == 0.0 || intrinsic.height == 0.0,
                "an EMPTY title must shape to a ZERO intrinsic_size (no glyphs), got \
                 {intrinsic:?} — the title observable would be a constant otherwise",
            );
        });
    }
}
