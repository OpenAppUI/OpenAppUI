//! api-harden Wave 3 — **PRELUDE-tier reachability + completeness gate.**
//!
//! Wave 1/2 closed the *crate-root* tier of the seven CARD-7 reachability
//! bugs: `seam_umbrella_reachability_model_view.rs` proves the model-view
//! family resolves through `openapp::` paths, and `apih_umbrella_surface_gate.rs`
//! is the mechanical recurrence guard over the crate-ROOT `pub use` surface.
//!
//! Neither touches the SECOND tier of Doctrine rule 9 — *reachability is BOTH
//! crates AND the prelude glob*. A catalog widget that lands a crate-root
//! re-export but forgets its `pub mod prelude` companion ships root-reachable
//! but `use openapp::prelude::*;`-UNREACHABLE — the exact defect
//! `prelude_completion_p413_p414.rs` pins for the P4.13/P4.14 families, but the
//! whole P5.3 model-view family (ListView / TableView / VirtualList) plus
//! SplitButton / CustomPaint / SegmentedControl::size(ControlSize) / the `Pct`
//! sugar / NumberField / Tree had NO prelude-tier witness (synthesis coverage
//! gap: "Whole umbrella P5.3 model-view family … have NO umbrella-reachability
//! witness").
//!
//! This file supplies both halves, deliberately mirroring the two sanctioned
//! styles already in the tree:
//!
//! 1. **Compile-time reachability (band-aid-immune).** The `prelude_half`
//!    module imports ONLY `use openapp::prelude::*;` — never `openapp::{…}` /
//!    `crate::`. A symbol present at the umbrella root but MISSING from the
//!    prelude glob does NOT satisfy an unqualified reference here; resolution
//!    fails with E0412 / E0425 / E0433 / E0599 and the whole binary goes RED.
//!    This cannot be band-aided green — the only way to compile the module is
//!    to make each name genuinely resolve through the prelude. Mirrors
//!    `prelude_completion_p413_p414.rs` / `sa_weather_tier1_umbrella_reachability.rs`.
//!
//! 2. **Prelude-symbol identity (no divergent shadow / no collision).** For a
//!    representative set, a fn unifies the prelude-glob-named type with the
//!    crate-root-named type (`fn f(v: TableView<M>) -> openapp::TableView<M> { v }`).
//!    This type-checks ONLY when the prelude re-export is the SAME canonical
//!    symbol as the root one — a future maintainer who preludes a *different*
//!    `TableView` (a shadowing collision) fails this identity check even though
//!    the crate still compiles.
//!
//! 3. **Mechanical completeness recurrence guard (source LINT).** The
//!    umbrella-root reachability set proven by `seam_umbrella_reachability_*`
//!    must ALSO appear in the `pub mod prelude` block. A structured scan of
//!    that block asserts each curated catalog name is present — so the NEXT
//!    widget that lands a root re-export but forgets the prelude companion
//!    FAILS here rather than shipping prelude-unreachable. Sibling of
//!    `apih_umbrella_surface_gate.rs` (which guards the ROOT tier).

#![forbid(unsafe_code)]

// ─────────────────────────────────────────────────────────────────────────
// 1 + 2 — compile-time reachability + symbol identity through the prelude.
// ─────────────────────────────────────────────────────────────────────────
#[allow(dead_code, unused_imports)]
mod prelude_half {
    // The SOLE import. Anything named below that is not in the prelude glob is
    // unresolved → the binary fails to compile (the RED signal).
    use openapp::prelude::*;

    // ── P5.3 model-view family — TYPES reachable unqualified ──────────────
    fn _lv_type<M, W>(_lv: &ListView<M, W>)
    where
        M: ListModel,
        M::Item: Clone + 'static,
        W: Widget,
    {
    }
    fn _vl_type<M, W>(_vl: &VirtualList<M, W>)
    where
        M: ListModel,
        M::Item: Clone + 'static,
        W: Widget,
    {
    }
    fn _tv_type<M: TableModel>(_tv: &TableView<M>)
    where
        M::Item: Clone + 'static,
        M::ColumnId: Send,
    {
    }

    // ── model-view free CONSTRUCTORS reachable + callable (generic helpers,
    //    type-checked at definition though never invoked — Rust checks every
    //    fn body against its bounds regardless of call sites) ───────────────
    fn _mk_virtual_list<M, W>(
        m: M,
        tpl: impl Fn(&M::Item, openapp::ReadSignal<openapp::ItemState>) -> W + 'static,
    ) -> VirtualList<M, W>
    where
        M: ListModel,
        M::Item: Clone + 'static,
        W: Widget,
    {
        virtual_list(m, tpl)
    }

    fn _mk_list_view<M, W>(
        m: M,
        tpl: impl Fn(&M::Item, openapp::ReadSignal<openapp::ItemState>) -> W + 'static,
    ) -> ListView<M, W>
    where
        M: ListModel,
        M::Item: Clone + 'static,
        W: Widget,
    {
        list_view(m, tpl)
    }

    fn _mk_table_view<M: TableModel>(m: M) -> TableView<M>
    where
        M::Item: Clone + 'static,
        M::ColumnId: Send,
    {
        table_view(m)
    }

    // Concrete end-to-end construction over the prelude-reachable `VecModel`
    // — proves the list family is not merely nameable but callable through the
    // prelude glob ALONE (no `openapp::` path anywhere in this module).
    fn _construct_list_view_via_prelude() -> ListView<VecModel<i32>, impl Widget> {
        list_view(VecModel::from(vec![1, 2, 3]), |_item: &i32, _| container())
    }

    // ── CustomPaint — type + constructor (closure params inferred from the
    //    prelude-reachable `custom_paint` signature; no direct Painter import) ─
    fn _mk_custom_paint(size: Size) -> CustomPaint {
        custom_paint(size, |_painter, _size| {})
    }

    // ── SegmentedControl::size(ControlSize) — the §35 size lever needs
    //    `ControlSize` prelude-reachable to name the argument ────────────────
    fn _mk_segmented_size(selected: Signal<u8>) -> SegmentedControl<u8> {
        segmented_control(selected).size(ControlSize::Large)
    }

    // ── Pct sizing sugar — `40.pct()` needs the `Pct` trait in scope, and
    //    `.width(..)` needs `Sizable`; both must resolve through the prelude ──
    fn _mk_pct_width() -> impl Widget {
        let pct: Dimension = 40.pct();
        container().width(pct)
    }

    // ── SplitButton — the TYPE is prelude-reachable, and the `split_button`
    //    constructor fn-path resolves through the prelude. The `MenuDef`
    //    parameter type is filled by inference from the fn signature (an
    //    inference placeholder does NOT require the inferred type to be
    //    nameable in this module), so this proves the constructor is
    //    prelude-reachable without asserting `MenuDef` is preluded. ──────────
    fn _split_button_type(_sb: &SplitButton) {}
    fn _split_button_ctor_is_prelude_reachable() {
        let _f: fn(Signal<bool>, _) -> SplitButton = split_button;
        let _ = _f; // silence unused
    }

    // ── NumberField — type + constructor over a prelude-reachable Signal ────
    fn _mk_number_field() -> NumberField<i32> {
        number_field(Signal::new(Some(0_i32)))
    }

    // ── Tree — type + concrete `from_root` construction. `TreeNode` /
    //    `TreeNodeId` are prelude-reachable, so a local node impl + the
    //    `Tree::from_root` constructor resolve through the prelude ALONE. ─────
    struct _Leaf;
    impl TreeNode for _Leaf {
        fn label(&self) -> &str {
            "leaf"
        }
        fn children(&self) -> &[Self] {
            &[]
        }
        fn id(&self) -> TreeNodeId {
            TreeNodeId::from_hash(&"leaf")
        }
    }
    // Construct a `Tree` concretely via `Tree::from_root` — the `Tree` type,
    // the constructor, `TreeNode`, and `TreeNodeId` all resolve through the
    // prelude glob ALONE (no `openapp::` path anywhere in this module).
    fn _mk_tree_real() {
        let _t = Tree::from_root(_Leaf);
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 2 — Symbol IDENTITY: the prelude re-export is the SAME canonical type as the
// crate-root one (a divergent/colliding shadow would fail to unify). These fns
// name the prelude type on the parameter and the root type on the return.
// ─────────────────────────────────────────────────────────────────────────
#[allow(dead_code)]
mod identity {
    use openapp::prelude::{
        CustomPaint as PreludeCustomPaint, ListView as PreludeListView,
        NumberField as PreludeNumberField, SplitButton as PreludeSplitButton,
        TableView as PreludeTableView, VirtualList as PreludeVirtualList,
    };

    use openapp::{ListModel, TableModel, Widget};

    fn _id_list_view<M, W>(v: PreludeListView<M, W>) -> openapp::ListView<M, W>
    where
        M: ListModel,
        M::Item: Clone + 'static,
        W: Widget,
    {
        v
    }
    fn _id_table_view<M>(v: PreludeTableView<M>) -> openapp::TableView<M>
    where
        M: TableModel,
        M::Item: Clone + 'static,
        M::ColumnId: Send,
    {
        v
    }
    fn _id_virtual_list<M, W>(v: PreludeVirtualList<M, W>) -> openapp::VirtualList<M, W>
    where
        M: ListModel,
        M::Item: Clone + 'static,
        W: Widget,
    {
        v
    }
    fn _id_split_button(v: PreludeSplitButton) -> openapp::SplitButton {
        v
    }
    fn _id_custom_paint(v: PreludeCustomPaint) -> openapp::CustomPaint {
        v
    }
    fn _id_number_field<T: openapp::Number>(v: PreludeNumberField<T>) -> openapp::NumberField<T> {
        v
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 3 — Mechanical completeness recurrence guard over the `pub mod prelude`
// block. Every curated catalog name proven root-reachable by the
// `seam_umbrella_reachability_*` suite must ALSO be present in the prelude
// block. A future root-only re-export (the P4.13/P4.14 defect class) is caught
// here rather than shipping prelude-unreachable.
// ─────────────────────────────────────────────────────────────────────────

/// The catalog names that MUST be prelude-reachable (per Doctrine rule 9). Each
/// is independently proven *nameable* through the prelude by `prelude_half`
/// above; this list is the source-surface recurrence guard so a maintainer who
/// forgets the prelude companion for a NEW sibling fails a cheap lint too.
const PRELUDE_REQUIRED_CATALOG: &[&str] = &[
    // P5.3 model-view family (the seven CARD-7 root bugs).
    "list_view",
    "ListView",
    "table_view",
    "TableView",
    "virtual_list",
    "VirtualList",
    "split_button",
    "SplitButton",
    "custom_paint",
    "CustomPaint",
    "segmented_control",
    "SegmentedControl",
    "ControlSize",
    "Pct",
    // Fixed-surface depth widgets in this region. NOTE: the free `tree()`
    // constructor is DELIBERATELY not surfaced through the umbrella (the
    // widgets root renames it `tree_widget` to avoid colliding with `pub mod
    // tree`, and the umbrella exposes `Tree::from_root` as the entry instead),
    // so it is intentionally absent from BOTH the root and the prelude and is
    // NOT a required name here. `Tree` / `TreeNode` / `TreeNodeId` ARE the
    // umbrella-reachable identities and must be preluded.
    "number_field",
    "NumberField",
    "Tree",
    "TreeNode",
    "TreeNodeId",
];

fn umbrella_lib_src() -> String {
    let manifest = env!("CARGO_MANIFEST_DIR"); // .../crates/openapp
    std::fs::read_to_string(format!("{manifest}/src/lib.rs"))
        .unwrap_or_else(|e| panic!("cannot read umbrella src/lib.rs: {e}"))
}

/// Slice out the `pub mod prelude { … }` block body by brace-matching from the
/// module header. Deliberately structured (not a whole-file grep) so a name
/// that lives at the crate ROOT but NOT in the prelude does not false-satisfy.
///
/// Comments are stripped FIRST so the many doc-comment mentions of
/// "`pub mod prelude`" earlier in the file cannot be mistaken for the real
/// module declaration (they would slice a 40-byte non-block).
fn prelude_block(raw: &str) -> String {
    let src = strip_line_comments(raw);
    let src = src.as_str();
    let head = src
        .find("pub mod prelude")
        .expect("umbrella must declare `pub mod prelude`");
    let open = src[head..]
        .find('{')
        .map(|i| head + i)
        .expect("prelude module must have an opening brace");
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return src[open + 1..i].to_string();
                }
            }
            _ => {}
        }
        i += 1;
    }
    panic!("unbalanced braces scanning the prelude block");
}

/// Strip `//`-style line comments so a doc-comment mentioning a name can never
/// false-match a `pub use`. (The prelude block is heavily commented.)
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// True if `name` appears in `hay` delimited by non-identifier chars.
fn contains_word(hay: &str, name: &str) -> bool {
    let bytes = hay.as_bytes();
    let nb = name.as_bytes();
    if nb.is_empty() {
        return false;
    }
    let mut start = 0usize;
    while let Some(pos) = hay[start..].find(name) {
        let idx = start + pos;
        let before_ok = idx == 0 || !is_ident_byte(bytes[idx - 1]);
        let after = idx + nb.len();
        let after_ok = after >= bytes.len() || !is_ident_byte(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[test]
fn every_required_catalog_name_is_reachable_through_the_prelude_block() {
    let src = umbrella_lib_src();
    let block = strip_line_comments(&prelude_block(&src));

    // Sanity: the parser actually captured a substantial prelude surface
    // (guards against a silent slice breakage that would false-GREEN the gate).
    assert!(
        block.len() > 500,
        "prelude-block slicer regressed — only {} bytes captured (expected the \
         full `pub mod prelude` body)",
        block.len()
    );

    let mut missing: Vec<&str> = Vec::new();
    for name in PRELUDE_REQUIRED_CATALOG {
        if !contains_word(&block, name) {
            missing.push(name);
        }
    }

    assert!(
        missing.is_empty(),
        "these catalog names are root-reachable but MISSING from the `openapp` \
         prelude block (add a `pub use` companion inside `pub mod prelude`, per \
         Doctrine rule 9 — reachability is the root AND the prelude):\n  {}",
        missing.join("\n  ")
    );
}

/// The compile-time reachability + identity halves above are the load-bearing
/// (band-aid-immune) proof; this node gives the harness a runnable green result
/// once the file compiles.
#[test]
fn prelude_reachability_compiles() {}
