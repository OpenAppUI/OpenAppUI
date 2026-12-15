//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.2-AppShellFoundations p62-01.
//!
//! SOURCE-PRESENCE guard pinning the full spec'd public surface of the
//! documented-but-unbuilt `TabPanel` / `TabPosition` widget
//! (`crates/openapp-widgets/src/tab_panel.rs`, to be re-exported from
//! `crates/openapp-widgets/src/lib.rs` beside `SegmentedControl`/`Stack`, AND
//! from the `openapp` umbrella crate `crates/openapp/src/lib.rs`).
//!
//! # Why RED today
//! `WIDGETS.md` §27 (`docs/WIDGETS.md:1189`, surface block `:1196`) specs the
//! `TabPanel<T: Clone + Eq + 'static>` widget — `new(selected: Signal<T>)` /
//! `tab` / `on_change` / `position(TabPosition)` (`Top`/`Bottom`/`Left`/`Right`)
//! / `closable` / `on_close` — and lists `TabPanel` among the 12 shipped
//! Containers (`docs/WIDGETS.md:15`), "Stable from v0.1." But at base ref
//! `8c0b5cb9` (origin/main, includes Phase 6.1) the widget is ABSENT:
//!   - `crates/openapp-widgets/src/tab_panel.rs` DOES NOT EXIST (verified: no
//!     such file).
//!   - no `pub struct TabPanel` / `pub enum TabPosition` / `pub fn tab_panel`
//!     anywhere under `crates/` (verified: `grep -rn 'struct TabPanel\|enum
//!     TabPosition\|fn tab_panel' crates/` is empty — the only `TabPanel`
//!     tokens in the tree are PROSE in rustdoc/comments: `drag.rs:84/169`,
//!     `drag_cross_window_forwarding.rs:27`, and a cancelled-v0.2-consumer
//!     comment at `openapp-widget/src/lib.rs:318`, NOT the container widget).
//!   - no `pub use tab_panel::` re-export in
//!     `crates/openapp-widgets/src/lib.rs`, and no `tab_panel`/`TabPanel`/
//!     `TabPosition` in the `openapp` umbrella crate.
//!
//! # Why SOURCE-PRESENCE, not BEHAVIORAL
//! The `TabPanel`/`TabPosition` types and their builders are ABSENT, so a
//! compiling behavioral RED is impossible: naming `TabPanel::new(..)` in test
//! code would be an E0433 unresolved-import COMPILE error, NOT a right-reason
//! runtime RED. Per the ABSENT-API witness idiom (precedent:
//! `crates/openapp-widgets/tests/spec_3/spec_red_p61_stack_api.rs`,
//! `crates/openapp-widgets/tests/spec_red_p5_3_table_view_api.rs`,
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`),
//! this guard reads the target sources as TEXT via `std::fs::read_to_string`,
//! STRIPS comments (`//` line AND `/* … */` block — so a rustdoc MENTION of
//! `TabPanel`/`tab_panel`/`TabPosition` or a commented-out stub cannot
//! false-green), normalizes whitespace (robust to rustfmt line-wrapping +
//! multiline trailing commas), and asserts EACH spec'd public-surface fragment
//! is present in live (comment-stripped) code. The file references NO crate
//! symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES
//! today and FAILS today: the read of the absent `tab_panel.rs` is DEFENSIVE
//! (`try_read` → `None` → `""`, never a `.expect()`/`panic!`), so each presence
//! `assert!` fires at its OWN genuine source-presence claim with a clear,
//! gap-naming message — NOT a compile/setup/missing-file panic dressed as the
//! assertion.
//!
//! The genuine BEHAVIORAL acceptance gates — the content SWITCH (only the
//! active tab body's `WidgetId` is returned from `Widget::children()`, so the
//! `paint_subtree` walk paints exactly one body; inactive bodies stay
//! arena-resident-but-unwalked), the self-managing selection read
//! (`selected.get()` in paint, `selected.set(value)` in `Widget::handle`,
//! the RadioGroup/SegmentedControl idiom — NEVER the P0-dead reactive-swap
//! path), the per-`TabPosition` structural placement, the TabBar header
//! hit-test, and the `AxRole::TabList` a11y node — are SPECIFIED in card
//! p62-01 as the execution-author behavioral witnesses, authored AT EXECUTION
//! once the types exist, NOT in this file.
//!
//! # Greens on
//! Card p62-01 building `TabPanel` to the WIDGETS.md §27 spec:
//! `tab_panel.rs` ships `pub struct TabPanel<T: Clone + Eq + 'static>`,
//! `pub enum TabPosition { Top, Bottom, Leading, Trailing }`, the free-fn
//! `pub fn tab_panel<T>(selected: Signal<T>) -> TabPanel<T>`, and the
//! `new`/`tab`/`on_change`/`position`/`closable`/`on_close` builders; AND the
//! re-export `pub use tab_panel::{tab_panel, TabPanel, TabPosition};` is added
//! to `crates/openapp-widgets/src/lib.rs` (beside `pub use segmented_control::`
//! @ :532 / `pub use stack::` @ :335), AND the `openapp` umbrella surfaces
//! `tab_panel`/`TabPanel`/`TabPosition` via its top-level
//! `pub use openapp_widgets::{ … }` block (the P4.14 SegmentedControl block @
//! `crates/openapp/src/lib.rs:879` is the precedent).
//!
//! # AP#18 revert-replay
//! Reverting the phase6.2 TabPanel wiring MUST re-RED this guard:
//!   - deleting `tab_panel.rs` → the defensive read returns `""` so the
//!     `pub struct TabPanel`/`pub enum TabPosition`/builder/free-fn assertions
//!     fail again;
//!   - dropping the `pub use tab_panel::{…}` line from the widgets `lib.rs`
//!     re-REDs the widgets-umbrella re-export assertion;
//!   - removing `tab_panel`/`TabPanel`/`TabPosition` from the `openapp`
//!     umbrella re-export block re-REDs the umbrella assertion.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert
//! the assertions. It is a tracked intentional RED. Registry:
//! `docs/build/phase6.2-AppShellFoundations/INDEX.md`.

/// Read a path RELATIVE to this crate's manifest dir (`crates/openapp-widgets`).
/// Returns `None` for an absent file (the greenfield case at base ref —
/// `tab_panel.rs` does not exist yet) so each presence `assert!` lands at its
/// OWN genuine source-presence claim, not a generic file-read panic. That is
/// the right-reason RED (mirrors `spec_red_p5_3_table_view_api.rs`'s
/// `try_read_relative`).
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block — with
/// nesting depth) so that rustdoc/comment MENTIONS of `TabPanel`/`tab_panel`/
/// `TabPosition`/`Top`/`Bottom`/`Left`/`Right` cannot false-green a
/// signature-presence assertion. Mirrors the stripper in
/// `spec_red_p5_3_table_view_api.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for signature matching: collapse ALL ASCII whitespace runs to a
/// single space. Robust to rustfmt line-wrapping. Used for needles that may
/// legitimately carry interior spaces (`pub struct TabPanel<T: Clone + Eq`).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Strip ALL whitespace, then drop trailing commas before a close-delim. Robust
/// to rustfmt's no-space-around-punctuation output AND multiline trailing
/// commas. Used for needles whose canonical rustfmt form carries no interior
/// space (`pub fn tab_panel(`). Mirrors `spec_red_p61_stack_api.rs`'s `canon`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `TabPanel` + `TabPosition` public surface lands in
//           crates/openapp-widgets/src/tab_panel.rs (WIDGETS.md §27 :1196).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_public_api_present_with_full_signature() {
    let raw = match try_read_relative("src/tab_panel.rs") {
        Some(s) => s,
        None => panic!(
            "RED (right reason): crates/openapp-widgets/src/tab_panel.rs is ABSENT — \
             the phase6.2-AppShellFoundations p62-01 TabPanel widget must add it \
             (WIDGETS.md §27 :1189). Registry \
             docs/build/phase6.2-AppShellFoundations/INDEX.md"
        ),
    };
    let stripped = strip_comments(&raw);
    let norm = normalize_ws(&stripped);
    let cn = canon(&stripped);

    // The struct, generic over `T: Clone + Eq + Send + 'static` (V2: tab ids
    // become signal payloads, so the token model's cycle-proof `Send` bound
    // joined the generic — WIDGETS.md §27 needs the same amendment in the
    // pending doc PR; pin and doc must move together). Allow the bound inline
    // OR a where-clause variant (`pub struct TabPanel<T>`).
    assert!(
        norm.contains("pub struct TabPanel<T: Clone + Eq + Send + 'static>")
            || cn.contains(&canon("pub struct TabPanel<T:Clone+Eq+Send+'static>"))
            || cn.contains(&canon("pub struct TabPanel<T>")),
        "p62-01: src/tab_panel.rs must declare `pub struct TabPanel<T: Clone + Eq + Send + 'static>` \
         (WIDGETS.md §27, V2-amended), but it is absent in live (comment-stripped) code."
    );

    // The position enum + ALL FOUR variants (WIDGETS.md §27 comment
    // `// Top, Bottom, Leading, Trailing`). The enum declaration token + each variant.
    assert!(
        cn.contains(&canon("pub enum TabPosition")),
        "p62-01: src/tab_panel.rs must declare `pub enum TabPosition`, but it is absent in \
         live code."
    );
    for variant in ["Top", "Bottom", "Leading", "Trailing"] {
        // Pin the variant inside the TabPosition enum body. The comment-stripped
        // body is `pub enum TabPosition{Top,Bottom,Leading,Trailing}` (canon); slice
        // from the enum keyword to its closing brace and require the variant.
        let body_present = cn
            .split("pubenumTabPosition")
            .nth(1)
            .and_then(|seg| seg.split('}').next())
            .map(|body| body.split(['{', ',', '}']).any(|tok| tok.trim() == variant))
            .unwrap_or(false);
        assert!(
            body_present,
            "p62-01: `pub enum TabPosition` must carry the `{variant}` variant (WIDGETS.md \
             §27 `Top, Bottom, Leading, Trailing`), but it is absent in live code."
        );
    }

    // The free-fn constructor `tab_panel<T>(selected: Signal<T>) -> TabPanel<T>`
    // (house convention, mirrors `segmented_control`/`stack`/`radio_group`). The
    // selection model is the caller-owned `Signal<T>` (RadioGroup/SegmentedControl
    // idiom), NOT the P0-dead reactive-swap path.
    assert!(
        cn.contains(&canon("pub fn tab_panel")) && cn.contains(&canon("SignalBinding<T>")),
        "p62-01: src/tab_panel.rs must expose the free-fn \
         `pub fn tab_panel<T>(selected: Signal<T>) -> TabPanel<T>` (the caller-owned \
         `Signal<T>` selection, the SegmentedControl/RadioGroup idiom), but it is absent in \
         live code."
    );

    // The §27 builder methods (WIDGETS.md §27 :1199-1204). Pin each method name
    // PLUS a load-bearing token so a wrong-shaped stub cannot false-green.
    //   new(selected: Signal<T>)
    assert!(
        cn.contains(&canon("pub fn new(")) && cn.contains(&canon("SignalBinding<T>")),
        "p62-01: TabPanel must expose `pub fn new(selected: Signal<T>) -> Self` (WIDGETS.md \
         §27 :1199 — the caller-owned selection Signal), but it is absent in live code."
    );
    //   tab(value: T, label: impl Into<MaybeSignal<String>>, content: impl Widget)
    assert!(
        cn.contains(&canon("pub fn tab("))
            && cn.contains(&canon("MaybeSignal<String>>,content:implWidget"))
            && cn.contains(&canon("impl Widget")),
        "p62-01: TabPanel must expose \
         `pub fn tab(self, value: T, label: impl Into<MaybeSignal<String>>, content: impl Widget) -> Self` \
         (WIDGETS.md §27 :1200 — the content-host builder, content stored inline via \
         InlineChildBuf), but it is absent in live code."
    );
    //   NO on_change(handler) — owner ruling #1 (audit 2026-09, A6-15): the
    //   selection is STATE on the bound `Signal<T>`; a callback builder must
    //   not come back.
    assert!(
        !cn.contains(&canon("pub fn on_change(")),
        "owner ruling #1: TabPanel must NOT expose a `pub fn on_change(..)` callback \
         builder — observe the bound `selected` Signal with an `effect`."
    );
    //   position(pos: TabPosition)
    assert!(
        cn.contains(&canon("pub fn position(")) && cn.contains(&canon(": TabPosition")),
        "p62-01: TabPanel must expose `pub fn position(self, pos: TabPosition) -> Self` \
         (WIDGETS.md §27 :1202), but it is absent in live code."
    );
    //   closable(closable: bool)
    assert!(
        cn.contains(&canon("pub fn closable(")) && cn.contains(&canon(": bool")),
        "p62-01: TabPanel must expose `pub fn closable(self, closable: bool) -> Self` \
         (WIDGETS.md §27 :1203), but it is absent in live code."
    );
    //   closed() -> Event<T> — owner ruling #1 (audit 2026-09, A6-15 / W3): the
    //   close affordance is a ONE-SHOT carrying the closed tab's value; the
    //   `on_close(handler)` callback builder is DELETED and must not come back.
    assert!(
        cn.contains(&canon("pub fn closed(&self) -> Event<T>")),
        "owner ruling #1: TabPanel must expose `pub fn closed(&self) -> Event<T>` \
         (WIDGETS.md §27 — the close one-shot), but it is absent in live code."
    );
    assert!(
        !cn.contains(&canon("pub fn on_close(")) && !cn.contains(&canon("pub fn on_detach(")),
        "owner ruling #1: TabPanel must NOT expose `pub fn on_close(..)` / `pub fn on_detach(..)` \
         callback builders — subscribe to `closed()` / `detached()`."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `tab_panel`/`TabPanel`/`TabPosition` are re-exported from the
//           openapp-widgets crate root (crates/openapp-widgets/src/lib.rs),
//           beside the SegmentedControl/Stack container re-exports.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_reexported_from_widgets_umbrella() {
    let raw = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this witness \
             if the crate moved. (Registry docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&raw));

    assert!(
        norm.contains("mod tab_panel"),
        "p62-01: crates/openapp-widgets/src/lib.rs must declare the `tab_panel` module \
         (`mod tab_panel;` / `pub mod tab_panel;`, mirroring `pub mod segmented_control;` @ \
         :260), but it is absent in live code."
    );

    // Match each item as a whole token inside a `pub use tab_panel::{ … };`
    // block (robust to rustfmt wrapping + word-boundary safe so neither item
    // satisfies another's check — `TabPanel` must NOT be matched by a
    // `TabPosition` substring scan).
    let reexports = |item: &str| -> bool {
        norm.contains("pub use tab_panel::{")
            && norm.split("pub use tab_panel::{").skip(1).any(|seg| {
                let list = seg.split("};").next().unwrap_or(seg);
                list.split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item)
            })
    };
    for item in ["tab_panel", "TabPanel", "TabPosition"] {
        assert!(
            reexports(item),
            "p62-01: the openapp-widgets crate root must re-export `{item}` via \
             `pub use tab_panel::{{ tab_panel, TabPanel, TabPosition }};` (beside \
             `pub use segmented_control::{{…}};` @ :532 / `pub use stack::{{stack, Stack}};` @ \
             :335), but it is absent in live code. (AP#18: deleting this re-export must re-RED \
             this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — `tab_panel`/`TabPanel`/`TabPosition` are surfaced from the
//           `openapp` umbrella crate (crates/openapp/src/lib.rs) via a
//           top-level `pub use openapp_widgets::{ … }` block (the P4.14
//           SegmentedControl block @ :879 is the precedent).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_surfaced_from_openapp_umbrella() {
    // Reach the SIBLING `openapp` crate source from this crate's manifest dir
    // (`crates/openapp-widgets`): `../openapp/src/lib.rs`.
    let raw = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the umbrella crate) reachable \
             at ../openapp/src/lib.rs from this crate — re-anchor this witness if the layout \
             moved. (Registry docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&raw));

    // The umbrella surfaces widgets via `pub use openapp_widgets::{ … };`
    // blocks. Match each item as a whole token inside any such block (the P4.14
    // SegmentedControl block re-exports `segmented_control, …, SegmentedControl`
    // the same way). Word-boundary safe so `TabPanel` is not satisfied by
    // `TabPosition` and vice-versa.
    let surfaced = |item: &str| -> bool {
        norm.contains("pub use openapp_widgets::{")
            && norm.split("pub use openapp_widgets::{").skip(1).any(|seg| {
                let list = seg.split("};").next().unwrap_or(seg);
                list.split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item)
            })
    };
    for item in ["tab_panel", "TabPanel", "TabPosition"] {
        assert!(
            surfaced(item),
            "p62-01: the openapp umbrella (crates/openapp/src/lib.rs) must surface `{item}` \
             via a top-level `pub use openapp_widgets::{{ … {item} … }};` block (the P4.14 \
             SegmentedControl block @ :879 is the precedent), but it is absent in live code. \
             (AP#18: removing it from the umbrella re-export must re-RED this guard.)"
        );
    }
}
