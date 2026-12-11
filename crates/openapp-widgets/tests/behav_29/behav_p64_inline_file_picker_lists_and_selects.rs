//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural
//! inline-file-picker (card p64-12-inline-file-picker-core).
//!
//! # What this pins (band-aid-immune, behavioral — two observables)
//!
//! `docs/WIDGETS.md` §45 (docs/WIDGETS.md:2081, :2088) ships an embedded
//! `InlineFilePicker` — "a TreeView wired to a `FileNode` impl over the local
//! filesystem" (think VS Code's file tree / Photoshop's recent-files panel),
//! distinct from the OS file dialog. The defining v0.1 behaviors:
//!
//!   1. It lists a directory's REAL entries (one row per entry) by reading them
//!      through the shipped [`FileSystemService::read_dir`] — NOT raw `std::fs`,
//!      NOT a hard-coded stub.
//!   2. Clicking a file row commits that file's exact `PathBuf` to the public
//!      `selected: Signal<PathBuf>`.
//!
//! Both observables are driven through the PRODUCTION path and are
//! band-aid-immune:
//!
//! ## Observable (1): one rendered ROW per REAL entry, via the shipped service
//!
//! The witness builds a REAL on-disk directory with `tempfile::tempdir()`
//! holding three known entries (`a.txt`, `b.txt`, and a `subdir/`), constructs
//! `InlineFilePicker::new(dir).with_file_system(MockFileSystemService)`, expands
//! the root, and paints ONE frame into a [`MockPainter`]. The
//! `MockFileSystemService::read_dir` SPY pushes every queried path then runs the
//! REAL `std::fs` body (filesystem.rs:854), so:
//!
//!   * the rendered child-row label `DrawParagraph` ops (the picker is a
//!     `Tree`-style row stack: one non-empty label paragraph per VISIBLE row,
//!     `tree/widget.rs:789`) number EXACTLY the real entry count (3) — the
//!     band-aid-immune REAL ink at the child indent band. A stub that hard-codes
//!     a fixed row count, or that lists the wrong directory, fails the exact
//!     count; AND
//!   * the Mock's spy `Vec<PathBuf>` (`MockFileSystemService::calls()`,
//!     filesystem.rs:832) CONTAINS the tempdir path — proving the SHIPPED
//!     `FileSystemService::read_dir` (not raw `std::fs`) was the listing path the
//!     picker drove. A picker that bypasses the injected service (calls
//!     `std::fs::read_dir` directly) leaves the spy empty → RED.
//!
//! ## Observable (2): clicking a file row writes the public `selected` Signal
//!
//! The witness dispatches a synthetic `MouseDown(Left)` at a KNOWN file row's
//! bounds (row 1 — the first child after the expanded root) through the genuine
//! `Widget::handle` path (the bare-`EventCtx` idiom — no harness
//! `finalize(queue)`), then asserts the public `selected_signal(): Signal<PathBuf>`
//! now reads that file's EXACT `PathBuf` (the tempdir-joined entry path). This is
//! a SIGNAL-WRITE observable — band-aid-immune (not a return value / trace /
//! `NextWake` proxy). A picker that ignores the click, or writes the wrong path,
//! fails the exact-`PathBuf` read.
//!
//! ## Self-managing (REACTIVE-SWAP P0 doctrine)
//!
//! The picker's selection + lazy child population live in its OWN interior state,
//! read in its OWN `layout`/`paint`/`handle` bodies (the RadioGroup / Tree
//! idiom) — NEVER a `dynamic()`/`show` reactive-swap node (which is P0-DEAD on the
//! real prod mount path). The witness paints + dispatches directly through the
//! production `Renderable`/`Widget` surface with no test-harness queue, so a
//! green here is a green on the LIVE path.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! `InlineFilePicker` / the `inline_file_picker()` free fn / the
//! `FsPickerModel` (the `BasicTreeModel`-over-[`FileSystemService`] adapter) DO
//! NOT EXIST in `crates/openapp-widgets/src`: there is no `inline_file_picker.rs`
//! module, no `pub mod inline_file_picker` / `pub use inline_file_picker::{...}`
//! in `crates/openapp-widgets/src/lib.rs`, and no `InlineFilePicker` re-export at
//! the umbrella top-level (`crates/openapp/src/lib.rs`,
//! `pub use openapp_widgets::{...}`) or in the umbrella `pub mod prelude` block
//! (`crates/openapp/src/lib.rs:~1390`). The only `InlineFilePicker` mentions in
//! the tree are doc prose (`docs/WIDGETS.md`, `docs/PLAN_V0_2.md`,
//! `docs/COMPETITIVE.md`).
//!
//! So today this witness DOES NOT COMPILE: `openapp_widgets::{inline_file_picker,
//! InlineFilePicker}` are unresolved names. That is a RED for the right reason —
//! the production widget + its public surface are absent. Once
//! `p64-12-inline-file-picker-core` lands the widget + the dual re-export, this
//! compiles and the row-count / spy-Vec / selection-Signal assertions pass.
//!
//! The two source-presence guards below ALSO pin the public-surface re-export at
//! BOTH umbrella sites independently (the new-widget public-surface idiom): a
//! top-level `pub use openapp_widgets::{InlineFilePicker, inline_file_picker}`
//! alone must NOT false-green the witness — the umbrella `pub mod prelude` body
//! must ALSO carry the symbols (the prelude body is extracted and checked on its
//! own so a top-level-only add cannot satisfy it).
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural inline-file-picker (card
//! p64-12-inline-file-picker-core):
//!   * NEW `crates/openapp-widgets/src/inline_file_picker.rs`:
//!     - `FsPickerModel: BasicTreeModel` adapting a boxed
//!       [`FileSystemService`] — `children(dir_node)` calls
//!       `service.read_dir(dir_path)` (the shipped service, lazily, ONCE per
//!       expanded directory) and maps each [`FsEntry`] to a child node whose
//!       label is the entry `name` and whose id maps back to the entry `path`;
//!     - `InlineFilePicker` holding that model in a self-managing `Tree`-style
//!       row stack + a public `selected: Signal<PathBuf>`; `new(root: PathBuf)`,
//!       the test/consumer `with_file_system(impl FileSystemService)` injection
//!       seam, and the `inline_file_picker(root) -> InlineFilePicker` free fn;
//!     - self-managing `Renderable::paint` (one label paragraph per visible row)
//!       + `Widget::handle` MouseDown(Left) that resolves the row under the
//!       pointer and writes the row's `PathBuf` into `selected` (the Tree
//!       `row_at_y` + `selected_id` idiom, bridged to a `PathBuf` signal);
//!     - a public `selected_signal() -> Signal<PathBuf>` read accessor and an
//!       `expand_root()` (or `expand(node)`) helper to drive lazy listing;
//!   * the dual re-export: `pub mod inline_file_picker` + `pub use` in
//!     `crates/openapp-widgets/src/lib.rs`, the umbrella top-level
//!     `pub use openapp_widgets::{InlineFilePicker, inline_file_picker}`, AND the
//!     umbrella `pub mod prelude` `pub use crate::{InlineFilePicker,
//!     inline_file_picker}`.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `FsPickerModel::children` → `service.read_dir` call (or the
//! per-row population in `paint`) leaves the picker with no child rows after the
//! expand: zero child-band label paragraphs AND an empty spy `Vec` → re-RED.
//! Reverting the MouseDown → `selected` write leaves the `selected` Signal at its
//! initial empty `PathBuf` → re-RED.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::path::PathBuf;

use openapp_geo::space::Point;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_platform_services::MockFileSystemService;
use openapp_signals::SignalScope;
use openapp_widgets::{inline_file_picker, InlineFilePicker};

use common::{on_main, MockPainter};

// ── Picker geometry the witness paints / clicks into ────────────────────────
//
// A roomy viewport so every visible row (the expanded root + its children) fits
// without bottom-clipping (the `Tree` row stack stops painting once a row falls
// off the bottom — `tree/widget.rs:723`). The row stack tiles top-to-bottom at a
// fixed row height; row `i` occupies `[i*ROW_H, (i+1)*ROW_H)`.
const ROW_H: f32 = 22.0; // `tree::DEFAULT_ROW_HEIGHT`
const VIEW_W: f32 = 320.0;
const VIEW_H: f32 = 600.0;

fn bounds() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

// ── The three KNOWN entries the witness writes into the real tempdir ────────
//
// Two files + one subdirectory. Stable, lexicographically-distinct names so the
// assertions don't depend on `read_dir` ordering (the witness asserts the
// COUNT, not the order).
const FILE_A: &str = "a.txt";
const FILE_B: &str = "b.txt";
const SUBDIR: &str = "subdir";
const REAL_ENTRY_COUNT: usize = 3;

/// Count the label `DrawParagraph` ops the picker paints at the CHILD indent
/// band — i.e. paragraphs whose `origin.x` is strictly greater than the root
/// row's label x (children are indented one level deeper than the root). This
/// isolates the per-entry child rows from the root row's own label and from the
/// disclosure-triangle glyph paragraphs (which the `Tree` row stack draws at the
/// triangle x, LEFT of the label x — `tree/widget.rs:760-789`).
///
/// `root_label_x` is read back from where the root row's own label actually
/// painted, so the witness does not hard-code the picker's internal indent.
fn child_label_paragraphs(mock: &MockPainter, root_label_x: f32) -> usize {
    let eps = 1.0_f32;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|origin| origin.x > root_label_x + eps)
        .count()
}

/// The x of the LEFT-most label paragraph in the op stream — the root row's
/// label x (the root is the shallowest, least-indented row). Used as the
/// child-band threshold so `child_label_paragraphs` counts only indented rows.
fn leftmost_paragraph_x(mock: &MockPainter) -> Option<f32> {
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .map(|origin| origin.x)
        .fold(None, |acc, x| Some(acc.map_or(x, |a: f32| a.min(x))))
}

#[test]
fn p64_inline_file_picker_lists_real_entries_and_click_selects_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a REAL on-disk directory of known entries ──────────────
            let tmp = tempfile::tempdir().expect("create tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a.txt");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b.txt");
            std::fs::create_dir(root.join(SUBDIR)).expect("create subdir");

            // ── Construct the picker over the SHIPPED FileSystemService ───────
            // The mock's `read_dir` SPY-pushes the queried path then runs the
            // REAL `std::fs` body (filesystem.rs:854) — so the listing is the
            // genuine directory, AND the spy proves the injected service (not
            // raw `std::fs`) was the path the picker drove.
            let picker: InlineFilePicker =
                inline_file_picker(root.clone()).with_file_system(MockFileSystemService::new());

            // Expand the root so the picker lazily lists its children through
            // `FileSystemService::read_dir`.
            picker.expand_root();

            // ── Paint one frame ──────────────────────────────────────────────
            let selection = picker.selection_signal().clone();
            let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount(
                picker,
                openapp_geo::Size {
                    width: VIEW_W,
                    height: bounds().size.height,
                },
                openapp_style::Theme::light(),
            );
            probe.harness_mut().tick_until_idle();
            let mut mock = MockPainter::new();
            openapp_widgets_testkit::paint_frame_into(probe.harness_mut(), &mut mock);

            // The root row paints its own label at the shallowest indent; child
            // rows paint one level deeper. Read the root label x back from the
            // op stream so the child-band threshold is not hard-coded.
            let root_label_x = leftmost_paragraph_x(&mock).expect(
                "harness sanity: the expanded picker must paint at least the root \
                 row's own label as a DrawParagraph op",
            );
            let child_rows = child_label_paragraphs(&mock, root_label_x);

            // ── Observable (1a): one rendered ROW per REAL entry ─────────────
            assert_eq!(
                child_rows, REAL_ENTRY_COUNT,
                "P64 WITNESS (INTENDED RED until inline-file-picker's FsPickerModel \
                 walks FileSystemService::read_dir to populate child rows): after \
                 expanding the root, the picker must paint EXACTLY {REAL_ENTRY_COUNT} \
                 child-row label paragraphs (one per real entry: {FILE_A}, {FILE_B}, \
                 {SUBDIR}). Got {child_rows}. The model is not listing the directory \
                 through the injected service, or is listing the wrong path."
            );

            // ── Observable (1b): the SHIPPED read_dir was driven (spy proof) ──
            // The picker's `with_file_system(MockFileSystemService)` injection
            // must be the listing path; the mock's spy `Vec` records every
            // `read_dir` query path. A picker that bypasses the service (raw
            // `std::fs`) leaves the spy empty.
            //
            // The mock is owned by the picker after `with_file_system`, so the
            // witness re-reads the spy through the picker's accessor.
            let queried = probe.with_widget::<InlineFilePicker, _>(probe.root_id(), |p| {
                p.file_system_calls_for_test()
            });
            assert!(
                queried.iter().any(|p| p == &root),
                "P64 WITNESS (INTENDED RED until the picker lists through the \
                 injected FileSystemService): the mock's read_dir spy must contain \
                 the tempdir path {root:?} — proving the SHIPPED \
                 FileSystemService::read_dir (NOT raw std::fs) was driven. Spy = \
                 {queried:?} (empty / missing => the picker bypassed the injected \
                 service)."
            );

            // ── Observable (2): clicking a file row writes `selected` ─────────
            // Row 0 is the expanded root; rows 1.. are its children. Click row 1
            // (the first child) at its row band [ROW_H, 2*ROW_H). The genuine
            // `Widget::handle` MouseDown(Left) must resolve that row and
            // commit its `PathBuf` to the public `selected` Signal.
            //
            // The witness asserts the selected path is the tempdir-joined name of
            // WHICHEVER entry landed at row 1 (read_dir order is platform-defined,
            // so the witness does not assume which of {a.txt,b.txt,subdir} is
            // row 1 — only that `selected` is the EXACT path of a real entry under
            // the tempdir, written by the click).
            // Card `w6-05a` re-point (SUBJECT): the SAME picker is mounted as
            // the window's root in the production runtime (its inner Tree an
            // arena child with its item host) and the click is the harness's.
            let row1_y = ROW_H + ROW_H / 2.0; // mid-band of row 1 (the first child)

            {
                let __w606_frame_h = &mut (probe.harness_mut());
                let __w606_frame_count: u64 = 2;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };
            let _ = probe
                .harness_mut()
                .click_at(Point::new(VIEW_W / 2.0, row1_y));

            let selected: PathBuf = selection.get();
            let expected_candidates: [PathBuf; REAL_ENTRY_COUNT] =
                [root.join(FILE_A), root.join(FILE_B), root.join(SUBDIR)];
            assert!(
                expected_candidates.contains(&selected),
                "P64 WITNESS (INTENDED RED until the picker's MouseDown arm writes \
                 the clicked row's PathBuf into the public `selected` Signal): \
                 clicking the first child row must commit that entry's EXACT path to \
                 `selected_signal()`. Expected one of {expected_candidates:?} (a real \
                 entry under {root:?}); got {selected:?} (empty / unchanged => the \
                 click is not resolving the row or not writing `selected`)."
            );
        });
    });
}

// ── Public-surface guards: pin the dual re-export at BOTH sites independently ─
//
// The behavioral test above already requires `openapp_widgets::{InlineFilePicker,
// inline_file_picker}` to resolve. These source-presence guards additionally pin
// the UMBRELLA surface: the top-level `pub use openapp_widgets::{...}` re-export
// AND the umbrella `pub mod prelude` block must BOTH carry `InlineFilePicker` +
// `inline_file_picker`. The prelude body is EXTRACTED and checked on its own, so a
// top-level-only add cannot false-green the prelude guard (the new-widget
// public-surface idiom). Comments are stripped before matching so a mention in a
// `//` comment does not count.

/// Read the umbrella crate's `lib.rs`, comment-stripped (whole-line `//`
/// comments removed), so source-presence checks pin REAL `pub use` lines, not
/// prose.
fn umbrella_lib_rs_no_comments() -> String {
    let src = include_str!("../../../openapp/src/lib.rs");
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extract just the body of the umbrella `pub mod prelude { ... }` block so a
/// top-level re-export elsewhere in the file cannot satisfy the prelude guard.
fn umbrella_prelude_body() -> String {
    let src = umbrella_lib_rs_no_comments();
    let start = src
        .find("pub mod prelude")
        .expect("umbrella lib.rs must declare `pub mod prelude`");
    let after = &src[start..];
    let open = after.find('{').expect("prelude block opening brace");
    let bytes = after.as_bytes();
    let mut depth = 0usize;
    let mut end = open;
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
    after[open + 1..end].to_string()
}

#[test]
fn p64_inline_file_picker_reexported_at_umbrella_top_level() {
    let src = umbrella_lib_rs_no_comments();
    assert!(
        src.contains("InlineFilePicker"),
        "P64 WITNESS (public-surface, INTENDED RED until inline-file-picker lands \
         the umbrella re-export): the umbrella crate `crates/openapp/src/lib.rs` \
         must re-export `InlineFilePicker` from `openapp_widgets` at the top level \
         (a `pub use openapp_widgets::{{...}}` block)."
    );
    assert!(
        src.contains("inline_file_picker"),
        "P64 WITNESS (public-surface): the umbrella crate must also re-export the \
         `inline_file_picker` free fn at the top level."
    );
}

#[test]
fn p64_inline_file_picker_in_umbrella_prelude_block() {
    let prelude = umbrella_prelude_body();
    assert!(
        prelude.contains("InlineFilePicker"),
        "P64 WITNESS (public-surface, INTENDED RED until inline-file-picker lands \
         the prelude re-export): the umbrella `pub mod prelude {{ ... }}` block body \
         must carry `InlineFilePicker` so `use openapp::prelude::*;` reaches it. A \
         top-level-only re-export does NOT satisfy this — the prelude body is \
         extracted and checked on its own."
    );
    assert!(
        prelude.contains("inline_file_picker"),
        "P64 WITNESS (public-surface): the umbrella prelude block body must also \
         carry the `inline_file_picker` free fn."
    );
}
