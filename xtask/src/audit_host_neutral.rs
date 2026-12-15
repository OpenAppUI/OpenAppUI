//! `cargo xtask audit-host-neutral` — public-API audit policy P4: the umbrella
//! is the same on every host.
//!
//! ## The invariant this enforces
//!
//! The `openapp` umbrella is the ONE semver boundary, and a semver run on one
//! host cannot see the others. So **no host-only `pub` item sits on it**: a
//! `pub use` / `pub mod` / `pub fn` / `pub type` / `pub struct` / `pub enum` /
//! `pub trait` / `pub const` / `pub static` under a `#[cfg(…)]` that names the
//! compiling host (`target_os`, `windows`, `unix`, `target_family`) is a
//! finding, and so is a `pub enum` variant under any production `#[cfg(…)]`
//! (the enum's shape would follow a feature or a host). In
//! `openapp-platform-services`, a `pub type Platform… = …` alias under a cfg
//! is a finding too: the per-host selector is a newtype with a capability
//! query, never an alias whose arms name different types.
//!
//! A host fact is a typed value that is the same on every host
//! (`MainThread::current() -> Option<MainThread>`, `is_available()`), never an
//! export that exists on one host only.
//!
//! ## Exemptions
//!
//! A __test-support gate — `#[cfg(test)]`, `#[cfg(any(test, feature =
//! "__test-support"))]` — on the item or on an enclosing `mod` / `impl` /
//! `trait` block is outside the app API (the w6-10 census rule, evaluated
//! three-valued through [`CfgPredicate`](crate::audit_foreign_types::CfgPredicate)). `openapp::native_quit_probe` is the
//! one such module today. Restricted visibility (`pub(crate)` …) is not a
//! public item. A feature gate alone is not a host gate: `#[cfg(feature =
//! "skia")] pub use …` is allowed on an item (not on a variant).
//!
//! ## Scan strategy
//!
//! Pure string scanning over the lexed source (comments and literals
//! blanked), the `audit_foreign_types` idiom. The umbrella crate's `src/` is
//! scanned whole; the transitive reachability census (a re-export of a
//! host-gated item defined in a sub-crate) is the misc_13 graph test
//! `tests/misc_13/conf_api_host_neutral.rs`, which this leg mirrors for CI.
//! Exit 0 PASS, 1 FAIL (N findings), 2 tool error. No allow-list.

use std::path::{Path, PathBuf};

use crate::audit_foreign_types::{parse_cfg_attr, CfgPredicate};

/// One finding: the file, the line and the offending declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Workspace-relative source path.
    pub path: String,
    /// 1-based line of the offending declaration.
    pub line: u32,
    /// The declaration and the predicate it sits under.
    pub what: String,
}

/// Binary entry point: trailing argv after the subcommand.
pub fn run() -> i32 {
    run_with_args(&std::env::args().skip(2).collect::<Vec<_>>())
}

/// Inner entry point. Args do NOT include `argv[0]` or the subcommand; no
/// flags are supported.
pub fn run_with_args(args: &[String]) -> i32 {
    if let Some(a) = args.first() {
        eprintln!("[audit-host-neutral] error: unknown argument: {a}");
        eprintln!("usage: cargo xtask audit-host-neutral");
        return 2;
    }
    let root = crate::walk::resolve_workspace_root();
    println!("[audit-host-neutral] workspace root: {}", root.display());
    let findings = match scan_workspace(&root) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("[audit-host-neutral] error: {e}");
            return 2;
        }
    };
    for f in &findings {
        println!(
            "[audit-host-neutral] FINDING {}:{}: {}",
            f.path, f.line, f.what
        );
    }
    if findings.is_empty() {
        println!("[audit-host-neutral] PASS: the umbrella's surface is the same on every host");
        0
    } else {
        println!(
            "[audit-host-neutral] FAIL: {} host-gated item(s) on the umbrella; a host fact is a typed value, never a cfg export",
            findings.len()
        );
        1
    }
}

/// Scan `crates/openapp/src/**` for host-gated public items and gated enum
/// variants, and `crates/openapp-platform-services/src/**` for cfg-selected
/// `pub type Platform…` aliases.
pub fn scan_workspace(root: &Path) -> Result<Vec<Finding>, String> {
    let mut findings = Vec::new();
    for (dir, scope) in [
        ("crates/openapp/src", Scope::Umbrella),
        (
            "crates/openapp-platform-services/src",
            Scope::ServiceAliases,
        ),
    ] {
        let mut files: Vec<PathBuf> = Vec::new();
        crate::walk::collect_rs_files(&root.join(dir), &mut files)
            .map_err(|e| format!("{dir}: {e}"))?;
        files.sort();
        for abs in files {
            let rel = abs
                .strip_prefix(root)
                .unwrap_or(&abs)
                .to_string_lossy()
                .replace('\\', "/");
            let content = std::fs::read_to_string(&abs)
                .map_err(|e| format!("read {}: {e}", abs.display()))?;
            findings.extend(scan_file_content(&content, &rel, scope));
        }
    }
    Ok(findings)
}

/// Which rule set a file is scanned under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The umbrella crate: every host-gated `pub` item and every gated variant.
    Umbrella,
    /// The service crate: every cfg'd `pub type Platform…` alias.
    ServiceAliases,
}

/// Does the predicate name the compiling host anywhere in its tree?
fn names_host(pred: &CfgPredicate) -> bool {
    match pred {
        CfgPredicate::Leaf(key, _) => matches!(
            key.as_str(),
            "target_os" | "windows" | "unix" | "target_family"
        ),
        CfgPredicate::Not(inner) => names_host(inner),
        CfgPredicate::All(items) | CfgPredicate::Any(items) => items.iter().any(names_host),
    }
}

/// A predicate only a test world can satisfy (the w6-10 `possible` rule).
fn test_world_only(pred: &CfgPredicate) -> bool {
    pred.eval(&|key, value| match (key, value) {
        ("test", None) => Some(false),
        ("feature", Some("__test-support" | "__runtime-internal")) => Some(false),
        _ => None,
    }) == Some(false)
}

/// The `cfg` attributes (parsed) directly above line `idx`, reading upward
/// through the attribute / doc block.
fn cfgs_above(lines: &[&str], idx: usize) -> Vec<CfgPredicate> {
    let mut out = Vec::new();
    let mut i = idx;
    while i > 0 {
        i -= 1;
        let t = lines[i].trim_start();
        if t.is_empty() {
            break;
        }
        if !(t.starts_with("#[") || t.starts_with("#![") || t.starts_with("//")) {
            break;
        }
        if let Some(cfg) = parse_cfg_attr(t) {
            out.push(cfg);
        }
    }
    out
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The item sits inside a `mod` / `impl` / `trait` block whose own cfg is a
/// test-world gate (by indentation, the `audit_foreign_types` walk).
fn enclosed_by_test_world_block(lines: &[&str], idx: usize) -> bool {
    let mut item_indent = indent_of(lines[idx]);
    let mut i = idx;
    while i > 0 {
        i -= 1;
        let l = lines[i];
        let t = l.trim_start();
        if t.is_empty() {
            continue;
        }
        let ind = indent_of(l);
        if ind < item_indent
            && (t.starts_with("impl ")
                || t.starts_with("impl<")
                || t.starts_with("mod ")
                || t.starts_with("pub mod ")
                || t.starts_with("pub(crate) mod ")
                || t.starts_with("trait ")
                || t.starts_with("pub trait "))
        {
            if cfgs_above(lines, i).iter().any(test_world_only) {
                return true;
            }
            item_indent = ind;
        }
    }
    false
}

/// `pub <keyword>` at the start of a masked line (never `pub(crate)` …).
fn pub_item_keyword(masked: &str) -> Option<&'static str> {
    let t = masked.trim_start();
    let rest = t.strip_prefix("pub ")?;
    for kw in [
        "use ",
        "mod ",
        "fn ",
        "type ",
        "struct ",
        "enum ",
        "trait ",
        "const ",
        "static ",
        "unsafe fn ",
        "async fn ",
    ] {
        if rest.starts_with(kw) {
            return Some(kw.trim_end());
        }
    }
    None
}

/// Scan one file's content under `scope`; `rel_path` is reported only.
pub fn scan_file_content(content: &str, rel_path: &str, scope: Scope) -> Vec<Finding> {
    let lines: Vec<&str> = content.lines().collect();
    let lexed = match crate::walk::lex(content) {
        Ok(l) => l,
        Err(e) => {
            return vec![Finding {
                path: rel_path.into(),
                line: 0,
                what: format!("source does not lex: {e}"),
            }];
        }
    };
    let masked: Vec<&str> = lexed.code().lines().collect();
    let mut findings = Vec::new();
    let file_head_test_world = lines
        .iter()
        .take(60)
        .filter_map(|l| {
            parse_cfg_attr(l.trim_start()).filter(|_| l.trim_start().starts_with("#![cfg("))
        })
        .any(|cfg| test_world_only(&cfg));
    if file_head_test_world {
        return findings;
    }
    // Enum-variant scan state: the indentation of the open `pub enum {` block.
    let mut enum_indent: Option<usize> = None;
    for (idx, line) in masked.iter().enumerate() {
        let t = line.trim_start();
        if let Some(indent) = enum_indent {
            if t.starts_with('}') && indent_of(line) <= indent {
                enum_indent = None;
                continue;
            }
            if scope == Scope::Umbrella
                && !t.is_empty()
                && !t.starts_with('#')
                && !t.starts_with("//")
                && indent_of(line) > indent
            {
                let variant = t
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next()
                    .unwrap_or("");
                if !variant.is_empty() && variant.chars().next().is_some_and(char::is_uppercase) {
                    let cfgs = cfgs_above(&lines, idx);
                    if let Some(cfg) = cfgs.iter().find(|c| !test_world_only(c)) {
                        findings.push(Finding {
                            path: rel_path.into(),
                            line: (idx + 1) as u32,
                            what: format!("enum variant `{variant}` under cfg({})", render(cfg)),
                        });
                    }
                }
            }
            continue;
        }
        let Some(kw) = pub_item_keyword(line) else {
            continue;
        };
        if kw == "enum" && t.trim_end().ends_with('{') {
            enum_indent = Some(indent_of(line));
        }
        let cfgs = cfgs_above(&lines, idx);
        if cfgs.iter().any(test_world_only) || enclosed_by_test_world_block(&lines, idx) {
            continue;
        }
        match scope {
            Scope::Umbrella => {
                if let Some(cfg) = cfgs.iter().find(|c| names_host(c)) {
                    findings.push(Finding {
                        path: rel_path.into(),
                        line: (idx + 1) as u32,
                        what: format!("`{}` under cfg({})", lines[idx].trim(), render(cfg)),
                    });
                }
            }
            Scope::ServiceAliases => {
                if kw == "type" && t.starts_with("pub type Platform") {
                    if let Some(cfg) = cfgs.first() {
                        findings.push(Finding {
                            path: rel_path.into(),
                            line: (idx + 1) as u32,
                            what: format!(
                                "host-selected alias `{}` under cfg({})",
                                lines[idx].trim(),
                                render(cfg)
                            ),
                        });
                    }
                }
            }
        }
    }
    findings
}

fn render(pred: &CfgPredicate) -> String {
    match pred {
        CfgPredicate::Leaf(k, None) => k.clone(),
        CfgPredicate::Leaf(k, Some(v)) => format!("{k} = \"{v}\""),
        CfgPredicate::Not(inner) => format!("not({})", render(inner)),
        CfgPredicate::All(items) => format!(
            "all({})",
            items.iter().map(render).collect::<Vec<_>>().join(", ")
        ),
        CfgPredicate::Any(items) => format!(
            "any({})",
            items.iter().map(render).collect::<Vec<_>>().join(", ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whats(src: &str, scope: Scope) -> Vec<String> {
        scan_file_content(src, "x.rs", scope)
            .into_iter()
            .map(|f| format!("{}: {}", f.line, f.what))
            .collect()
    }

    #[test]
    fn host_gated_pub_items_and_gated_variants_are_findings() {
        let src = "\
#[cfg(target_os = \"macos\")]
pub use a::Mac;
#[cfg(any(target_os = \"linux\", windows))]
pub use a::{Tray, TrayConfig};
#[cfg(all(target_os = \"macos\", feature = \"spellcheck\"))]
pub fn os_learn_word() {}
#[cfg(unix)]
pub mod posix {}
pub mod prelude {
    #[cfg(windows)]
    pub use crate::Thing;
}
pub enum Catalogs {
    Static,
    #[cfg(feature = \"i18n-hot-reload\")]
    Watched { dir: u8 },
}
";
        assert_eq!(
            whats(src, Scope::Umbrella),
            [
                "2: `pub use a::Mac;` under cfg(target_os = \"macos\")",
                "4: `pub use a::{Tray, TrayConfig};` under cfg(any(target_os = \"linux\", windows))",
                "6: `pub fn os_learn_word() {}` under cfg(all(target_os = \"macos\", feature = \"spellcheck\"))",
                "8: `pub mod posix {}` under cfg(unix)",
                "11: `pub use crate::Thing;` under cfg(windows)",
                "16: enum variant `Watched` under cfg(feature = \"i18n-hot-reload\")",
            ]
        );
    }

    #[test]
    fn feature_gates_test_gates_restricted_visibility_and_comments_are_not_findings() {
        let src = "\
#[cfg(feature = \"skia\")]
pub use a::Cache;
#[cfg(any(test, feature = \"__test-support\"))]
pub fn probe() {}
#[cfg(feature = \"__test-support\")]
pub mod native_quit_probe {
    #[cfg(target_os = \"macos\")]
    pub use a::terminate_appkit_for_test;
}
#[cfg(target_os = \"macos\")]
pub(crate) fn crate_only() {}
#[cfg(target_os = \"macos\")]
fn private() {}

// Was: `#[cfg(target_os = \"macos\")] pub use a::Gone;`
pub use a::Kept;
pub enum Verdict {
    Correct,
    #[cfg(test)]
    Probe,
}
pub fn neutral() -> Option<u8> { None }
";
        assert!(
            whats(src, Scope::Umbrella).is_empty(),
            "{:?}",
            whats(src, Scope::Umbrella)
        );
    }

    #[test]
    fn a_cfg_selected_platform_alias_is_a_finding_and_a_newtype_is_not() {
        let src = "\
#[cfg(target_os = \"macos\")]
pub type PlatformUrlService = macos::url::MacosUrlService;
#[cfg(not(target_os = \"macos\"))]
pub type PlatformUrlService = NoopUrlService;
pub type PlatformAlwaysSame = NoopUrlService;
pub struct PlatformPrintService { inner: PrintBackend }
#[cfg(target_os = \"macos\")]
type PrintBackend = macos::print::MacosPrintService;
";
        assert_eq!(
            whats(src, Scope::ServiceAliases),
            [
                "2: host-selected alias `pub type PlatformUrlService = macos::url::MacosUrlService;` under cfg(target_os = \"macos\")",
                "4: host-selected alias `pub type PlatformUrlService = NoopUrlService;` under cfg(not(target_os = \"macos\"))",
            ]
        );
        assert!(whats(src, Scope::Umbrella)
            .iter()
            .all(|w| w.contains("PlatformUrlService")));
    }

    #[test]
    fn a_test_world_file_head_exempts_the_file() {
        let src =
            "#![cfg(any(test, feature = \"__test-support\"))]\n#[cfg(windows)]\npub fn f() {}\n";
        assert!(whats(src, Scope::Umbrella).is_empty());
    }
}
