//! `ServiceBackendKind` names only backends an app can be handed.
//!
//! `ServiceBackendKind` is an OUTPUT enum: an app matches the value a service's
//! `backend_kind()` returns, and the enum stays exhaustive so a new backend is
//! a compile error at that match. Every variant is therefore an arm the app
//! must write. A variant no app-world backend returns is a dead arm the app
//! cannot reach: a test double's identity, a backend nothing constructs, or the
//! backend of a service the umbrella does not export.
//!
//! Invariant: every `openapp::ServiceBackendKind` variant in the umbrella API
//! baseline is returned by the `backend_kind()` of a non-test backend
//! (`impl <Service> for <Type>` with a `Type` that is not a `Mock*` double)
//! of a service trait whose `backend_kind` is itself on the umbrella.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read src dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `(trait, type, block body)` for every `impl … Trait for Type { … }` in `src`.
fn impl_blocks(src: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(at) = rest.find("impl") {
        let after = &rest[at + 4..];
        let line_start = rest[..at].rfind('\n').map_or(0, |n| n + 1);
        let boundary_ok = rest[line_start..at].trim().is_empty() && after.starts_with([' ', '<']);
        let Some(open) = after.find('{') else { break };
        let header = &after[..open];
        let next_semicolon = after.find(';').unwrap_or(usize::MAX);
        if boundary_ok && header.contains(" for ") && next_semicolon > open {
            let (lhs, rhs) = header.split_once(" for ").expect("checked");
            let tr = lhs.split_whitespace().last().unwrap_or_default();
            let tr = tr.rsplit("::").next().unwrap_or_default();
            let tr: String = tr
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let ty: String = rhs
                .trim()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let body_start = at + 4 + open;
            let mut depth = 0usize;
            let mut end = body_start;
            for (i, ch) in rest[body_start..].char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = body_start + i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            out.push((tr, ty, rest[body_start..=end].to_string()));
            rest = &rest[end + 1..];
        } else {
            rest = &rest[at + 4..];
        }
    }
    out
}

fn variants_in(body: &str) -> BTreeSet<String> {
    body.split("ServiceBackendKind::")
        .skip(1)
        .map(|tail| {
            tail.chars()
                .take_while(|c| c.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|v| !v.is_empty())
        .collect()
}

#[test]
fn every_variant_is_returned_by_an_app_world_backend_of_an_umbrella_service() {
    let api = std::fs::read_to_string(manifest_dir().join("../../api/openapp.txt"))
        .expect("read the umbrella API baseline");
    let variants: BTreeSet<String> = api
        .lines()
        .filter_map(|l| l.strip_prefix("openapp::ServiceBackendKind::"))
        .filter_map(|l| l.strip_suffix(": variant"))
        .map(str::to_string)
        .collect();
    assert!(
        !variants.is_empty(),
        "the baseline lists ServiceBackendKind's variants"
    );
    let umbrella_services: BTreeSet<String> = api
        .lines()
        .filter(|l| l.contains("::backend_kind: trait-fn"))
        .filter_map(|l| l.strip_prefix("openapp::"))
        .filter_map(|l| l.split("::").next())
        .map(str::to_string)
        .collect();

    let mut files = Vec::new();
    rust_files(&manifest_dir().join("src"), &mut files);
    let mut producers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in &files {
        let src = std::fs::read_to_string(file).expect("read source");
        for (tr, ty, body) in impl_blocks(&src) {
            if !umbrella_services.contains(&tr) || ty.starts_with("Mock") {
                continue;
            }
            for v in variants_in(&body) {
                producers
                    .entry(v)
                    .or_default()
                    .push(format!("{ty} as {tr}"));
            }
        }
    }

    let dead: Vec<&String> = variants
        .iter()
        .filter(|v| !producers.contains_key(*v))
        .collect();
    assert!(
        dead.is_empty(),
        "ServiceBackendKind variants no app-world backend of an umbrella service returns \
         (a dead arm in every app match): {dead:?}\numbrella services: {umbrella_services:?}"
    );
}
