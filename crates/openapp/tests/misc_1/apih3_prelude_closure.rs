//! The umbrella surface is closed and has one name per item.
//!
//! Two halves:
//!
//! 1. **Compile half.** `prelude_half` imports ONLY `use openapp::prelude::*;`
//!    and names the node types the reactive constructors return, the types
//!    their callers must name, and the input types of prelude builders. A
//!    symbol that is on the root but not in the prelude does not resolve here,
//!    so the binary fails to compile. `net_half` wraps the bundled HTTP client
//!    in a delegating `HttpClient` through `openapp::net` alone.
//!
//! 2. **Index half.** Source-presence gates over the rendered public API
//!    `api/openapp.txt` (`cargo xtask api-baseline --write`):
//!    - the prelude closure: every type a prelude function names, every type a
//!      prelude builder or constructor (a method returning `Self`) takes, and
//!      every type a variant of a prelude enum carries is itself a prelude
//!      line. No allowlist: a finding names the missing type and where it was
//!      seen;
//!    - `openapp::grid` names exactly one item (the layout fn), not also a
//!      module;
//!    - no re-export line renames its item (one name per type);
//!    - the editor palette structs and their `defaults::` fns are gone;
//!    - the single-instance trait and its lock are gone (the app door is
//!      `WidgetApp::single_instance`);
//!    - the MIME query service is on the umbrella;
//!    - no `impl` line names a trait by a workspace sub-crate path (a sealed
//!      supertrait under a `__private` module is the one exception: it is
//!      unnameable by design);
//!    - `openapp::net::ureq_client` is on the umbrella.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

// ─────────────────────────────────────────────────────────────────────────
// 1 — compile half.
// ─────────────────────────────────────────────────────────────────────────
#[allow(dead_code, unused_imports)]
mod prelude_half {
    // The SOLE import: anything named below that is not in the prelude glob is
    // unresolved and the binary fails to compile.
    use openapp::prelude::*;

    // The node types the reactive constructors return.
    fn _reactive_nodes(
        _d: Option<Dynamic<u8>>,
        _f: Option<ForEach<u8>>,
        _c: Option<CrossFade<u8>>,
    ) {
    }

    // The proxy a background thread posts through, and its constructor.
    fn _proxy() -> Option<MainThreadProxy> {
        main_thread_proxy()
    }

    // The URL image cache beside `image` / `avatar` / `ImageSource`.
    fn _url_image(src: &ImageSource) -> UrlImageState {
        url_image_invalidate(src);
        let _ = url_image_evict(src);
        url_image_clear();
        url_image_state(src)
    }

    // Commands as one whole: the registry doors beside `scoped_action`, and the
    // types a shortcut resolution reports.
    fn _commands(window: WindowId, id: &ActionId, def: ActionDef) {
        let _: Event<()> = register_action(def);
        let _: Option<ActionDef> = action_in(id, window);
        let _: Vec<ActionDef> = registered_actions();
        let _: Vec<ActionDef> = registered_actions_in(window);
        let _: bool = run_action(id);
        let _: bool = run_action_in(id, window);
        unregister_action_in(id, window);
        unregister_action(id);
        let _: ActionPaletteItems = action_palette_items_keyed(Signal::new(false));
        let _: ActionPaletteItems = action_palette_items_keyed_in(Signal::new(false), window);
    }
    fn _shortcut_report(candidate: &ShortcutCandidate) -> (&ShortcutSource, bool) {
        (
            &candidate.source,
            candidate.disposition == ShortcutDisposition::NotAccelerator,
        )
    }

    // The layout node `grid()` returns.
    fn _grid() -> Grid {
        grid()
    }

    // The reading direction a widget author is handed.
    fn _direction(d: LayoutDirection) -> LayoutDirection {
        d
    }

    // The table column vocabulary beside `ColumnSort` / `SortOrder`.
    fn _columns<R: ModelRow>(_spec: Option<ColumnSpec<u8>>, _width: Option<ColumnWidth>) {}

    // The node `sheet_view` returns.
    fn _sheet(model: SheetModel) -> SheetView {
        sheet_view(model)
    }

    // The tree drag-and-drop payloads `Tree` hands out.
    fn _tree_events(_drop: Option<TreeDrop<u8>>, _move: Option<TreeMove<u8>>) {}

    // The entries `action_palette` takes.
    fn _palette_entry(_e: Option<CommandEntry>) {}

    // The origin every `WidgetApp::with_detached` names.
    fn _origin(_o: Option<OverlayOrigin>) {}

    // The payloads of the prelude `UiEvent` / `EventFilter` variants and of
    // `EventCtx::focus_arrival`.
    fn _input(_b: Option<MouseButton>, _p: Option<ScrollPhase>, _a: Option<FocusArrival>) {}

    // The chart node types the chart constructors return.
    fn _charts(_c: Option<Chart>, _t: Option<TypedChart<u8>>) {}

    // The text a `custom_paint` closure draws.
    fn _paragraph(p: &LaidOutParagraph) -> &dyn paint::Paragraph {
        p
    }
}

// The bundled transport is reachable for a custom client to delegate to.
#[allow(dead_code)]
mod net_half {
    use std::sync::Arc;

    use openapp::net::{HttpClient, NetError, Request, Response};

    struct Delegating {
        inner: Arc<dyn HttpClient>,
    }

    impl HttpClient for Delegating {
        fn execute(&self, request: &Request) -> Result<Response, NetError> {
            self.inner.execute(request)
        }
    }

    fn _wrap_bundled() -> Delegating {
        Delegating {
            inner: openapp::net::ureq_client(),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 2 — index half.
// ─────────────────────────────────────────────────────────────────────────

fn baseline() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Every `<path>: <rest>` line of the index, grouped by path.
fn entries(api: &str) -> BTreeMap<&str, Vec<&str>> {
    let mut map: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for line in api.lines() {
        if line.starts_with('#') {
            continue;
        }
        if let Some((path, rest)) = line.split_once(": ") {
            map.entry(path).or_default().push(rest);
        }
    }
    map
}

/// Every `openapp::<path>` an index signature names, without the `openapp::`
/// prefix (`openapp::space::Point<S>` yields `space::Point`).
fn named_paths(sig: &str) -> Vec<String> {
    const PREFIX: &str = "openapp::";
    let bytes = sig.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = sig[from..].find(PREFIX) {
        let start = from + at;
        from = start + PREFIX.len();
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
            continue;
        }
        let mut end = from;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b':')
        {
            end += 1;
        }
        let path = sig[from..end].trim_end_matches(':');
        if !path.is_empty() && !path.starts_with("prelude::") {
            out.push(path.to_string());
        }
        from = end.max(from);
    }
    out
}

/// A signature without its trailing `(canonical …)` / `[in impl …]` note.
fn signature(rest: &str) -> &str {
    let rest = rest.split(" (canonical ").next().unwrap_or(rest);
    rest.split(" [in impl").next().unwrap_or(rest)
}

/// The prelude closure rule, read off the index: every type a prelude function
/// names, every type a prelude builder or constructor (a method returning
/// `Self`) takes, and every type a variant of a prelude enum carries, is itself
/// reachable through `use openapp::prelude::*;`.
#[test]
fn every_type_a_prelude_item_hands_out_or_takes_is_in_the_prelude() {
    let api = baseline();
    let map = entries(&api);
    // prelude name → the umbrella path it re-exports.
    let mut prelude: BTreeMap<String, String> = BTreeMap::new();
    for (path, rests) in &map {
        let Some(name) = path.strip_prefix("openapp::prelude::") else {
            continue;
        };
        for rest in rests {
            if let Some(target) = rest.strip_prefix("re-export of openapp::") {
                prelude.insert(name.to_string(), target.to_string());
            }
        }
    }
    assert!(
        prelude.len() > 500,
        "the prelude was not read from the index ({} names)",
        prelude.len()
    );

    let mut missing: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut check = |sig: &str, origin: &str| {
        for path in named_paths(sig) {
            if !prelude.contains_key(&path) {
                missing.entry(path).or_default().insert(origin.to_string());
            }
        }
    };
    for target in prelude.values() {
        let root = format!("openapp::{target}");
        // A prelude function: its whole signature.
        for rest in map.get(root.as_str()).into_iter().flatten() {
            if rest.starts_with("fn") {
                check(signature(rest), target);
            }
        }
        // A prelude type: its builders / constructors (arguments) and its variants.
        let members = format!("{root}::");
        for (path, rests) in map.range(members.as_str()..) {
            let Some(member) = path.strip_prefix(members.as_str()) else {
                break;
            };
            if member.contains("::") {
                continue;
            }
            for rest in rests {
                let sig = signature(rest);
                if sig.starts_with("fn") && sig.contains(") -> Self") {
                    let args = sig.rsplit_once(") -> ").map_or(sig, |(args, _)| args);
                    check(args, path);
                } else if sig.starts_with("variant") {
                    check(sig, path);
                }
            }
        }
    }
    let findings: Vec<String> = missing
        .iter()
        .map(|(name, origins)| {
            let seen: Vec<&str> = origins.iter().map(String::as_str).take(3).collect();
            format!(
                "openapp::{name} is not in the prelude (named by {})",
                seen.join(", ")
            )
        })
        .collect();
    assert!(
        findings.is_empty(),
        "{} prelude closure findings:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// `openapp::grid` is the layout fn only, not also a module.
#[test]
fn openapp_grid_names_exactly_one_item() {
    let api = baseline();
    let grid: Vec<&str> = api
        .lines()
        .filter(|l| l.starts_with("openapp::grid: "))
        .collect();
    let nested: Vec<&str> = api
        .lines()
        .filter(|l| l.starts_with("openapp::grid::"))
        .collect();
    assert!(
        grid.len() == 1 && grid[0].starts_with("openapp::grid: fn") && nested.is_empty(),
        "`openapp::grid` must name only the layout fn; found {grid:?} and {} nested lines",
        nested.len()
    );
}

/// No re-export line renames its item: one umbrella name per type.
#[test]
fn no_re_export_renames_its_item() {
    let api = baseline();
    let renames: Vec<&str> = api
        .lines()
        .filter(|line| {
            let Some((path, rest)) = line.split_once(": ") else {
                return false;
            };
            let Some(target) = rest.strip_prefix("re-export of openapp::") else {
                return false;
            };
            path.rsplit("::").next() != target.rsplit("::").next()
        })
        .collect();
    assert!(
        renames.is_empty(),
        "renamed re-exports:\n{}",
        renames.join("\n")
    );
}

/// The editor palette structs (and the `defaults::` fns that build them) have
/// no consumer: the editors style through their kind-typed parts.
#[test]
fn the_editor_palette_structs_left_the_umbrella() {
    let api = baseline();
    let found: Vec<&str> = api
        .lines()
        .filter(|l| {
            l.contains("RichDocAreaTheme")
                || l.contains("CodeAreaTheme")
                || l.starts_with("openapp::defaults::rich_doc_area: ")
                || l.starts_with("openapp::defaults::code_area: ")
        })
        .collect();
    assert!(
        found.is_empty(),
        "palette lines still on the umbrella:\n{}",
        found.join("\n")
    );
}

/// The single-instance trait's only implementor is unnameable and no umbrella
/// item takes it; the app door is `WidgetApp::single_instance`.
#[test]
fn the_single_instance_trait_and_lock_left_the_umbrella() {
    let api = baseline();
    let found: Vec<&str> = api
        .lines()
        .filter(|l| {
            l.starts_with("openapp::SingleInstanceService")
                || l.starts_with("openapp::InstanceLock")
                || l.contains("for openapp::SingleInstanceService")
                || l.contains("impl openapp::SingleInstanceService")
                || l.contains("openapp::prelude::SingleInstanceService")
        })
        .collect();
    assert!(
        found.is_empty(),
        "single-instance lines still on the umbrella:\n{}",
        found.join("\n")
    );
}

/// The native MIME query service reaches an app that depends on `openapp` only.
#[test]
fn the_mime_service_is_on_the_umbrella() {
    let api = baseline();
    let mut findings = Vec::new();
    for (item, canonical) in [
        (
            "openapp::PlatformMimeService",
            "(canonical openapp_platform_services::",
        ),
        (
            "openapp::MimeService",
            "(canonical openapp_platform_services::",
        ),
        (
            "openapp::MimeType",
            "(canonical openapp_platform_services::",
        ),
    ] {
        let prefix = format!("{item}: ");
        if !api
            .lines()
            .any(|l| l.starts_with(&prefix) && l.contains(canonical))
        {
            findings.push(item);
        }
    }
    assert!(
        findings.is_empty(),
        "MIME service items missing from the umbrella: {findings:?}"
    );
}

/// An `impl` line never names a trait by a workspace sub-crate path an app
/// cannot write. A sealed supertrait under a `__private` module is unnameable
/// by design and is the one exception.
#[test]
fn no_impl_line_names_a_sub_crate_trait_path() {
    let api = baseline();
    let findings: Vec<&str> = api
        .lines()
        .filter(|line| {
            let Some((_, rest)) = line.split_once(": impl") else {
                return false;
            };
            let Some((head, _)) = rest.rsplit_once(" for ") else {
                return false;
            };
            let Some(trait_path) = head.split_whitespace().last() else {
                return false;
            };
            trait_path.starts_with("openapp_") && !trait_path.contains("::__private::")
        })
        .collect();
    assert!(
        findings.is_empty(),
        "impl lines naming a sub-crate trait path:\n{}",
        findings.join("\n")
    );
}

/// The bundled HTTP transport is reachable for a custom client to wrap.
#[test]
fn the_bundled_client_is_on_openapp_net() {
    let api = baseline();
    assert!(
        api.lines()
            .any(|l| l.starts_with("openapp::net::ureq_client: fn() -> ")),
        "no `openapp::net::ureq_client` line in api/openapp.txt"
    );
}
