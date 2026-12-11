//! Card `w6-05b2-iii` — ONE keyed mount/diff in the framework (w4-01's SSOT).
//!
//! `KeyedMounts` (openapp-widget `reactive_mount.rs`) is the one keyed cache of
//! mounted subtrees and its `reconcile` the one keyed diff: ForEach's rows and
//! an item host's band rows — a sheet's widget cells among them (card
//! `w6-05b3b`). The reorder pin
//! (keys permuted → the mounted ids survive, the order follows, zero mints)
//! is behav_44 `behav_p5_3_for_each_identity_churn_reorder::b13`.

/// Every `.rs` file under `crates/*/src`, as `(repo-relative path, source)`.
fn framework_sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for krate in std::fs::read_dir(&crates).expect("crates/").flatten() {
        walk(&krate.path().join("src"), &mut files);
    }
    files.sort();
    files
        .into_iter()
        .map(|path| {
            // Canonical repository paths keep both suffix guards portable on Windows.
            let rel = path
                .strip_prefix(&crates)
                .unwrap_or(&path)
                .display()
                .to_string()
                .replace('\\', "/");
            let src = std::fs::read_to_string(&path).unwrap_or_default();
            (rel, src)
        })
        .collect()
}

/// Every struct in `file` (nested modules included).
fn structs(file: &syn::File) -> Vec<&syn::ItemStruct> {
    fn items<'a>(list: &'a [syn::Item], out: &mut Vec<&'a syn::ItemStruct>) {
        for item in list {
            match item {
                syn::Item::Struct(s) => out.push(s),
                syn::Item::Mod(m) => {
                    if let Some((_, inner)) = &m.content {
                        items(inner, out)
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    items(&file.items, &mut out);
    out
}

/// A type's source text (whitespace removed), sliced by its span.
fn type_text(src: &str, ty: &syn::Type) -> String {
    let span = syn::spanned::Spanned::span(ty);
    let (start, end) = (span.start(), span.end());
    let lines: Vec<&str> = src.lines().collect();
    let mut text = String::new();
    for line in start.line..=end.line {
        let chars: Vec<char> = lines[line - 1].chars().collect();
        let from = if line == start.line { start.column } else { 0 };
        let to = if line == end.line {
            end.column
        } else {
            chars.len()
        };
        text.extend(&chars[from..to]);
    }
    text.retain(|c| !c.is_whitespace());
    text
}

fn idents(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|s| !s.is_empty())
        .collect()
}

const MAPS: &[&str] = &["HashMap", "IndexMap", "BTreeMap", "FxHashMap", "IndexSet"];

/// AP#15 — no keyed map of mounted subtrees outside `reactive_mount.rs`. A
/// mounted-subtree record is a struct with a bare `WidgetId` field and a bare
/// `SignalScope` field (one built subtree and its disposal unit); a keyed
/// map whose value is such a record, or a `(WidgetId, SignalScope)` tuple, is
/// a second copy of `KeyedMounts`.
#[test]
fn one_keyed_mount_and_diff_in_the_framework() {
    let sources = framework_sources();
    let parsed: Vec<(&str, &str, syn::File)> = sources
        .iter()
        .filter_map(|(path, src)| {
            syn::parse_file(src)
                .ok()
                .map(|f| (path.as_str(), src.as_str(), f))
        })
        .collect();
    assert!(
        parsed.len() > 100,
        "[w6-05b2-iii] parsed only {} framework files: the walk is vacuous",
        parsed.len()
    );
    let mut records: Vec<String> = Vec::new();
    for (_, src, file) in &parsed {
        for s in structs(file) {
            let types: Vec<String> = s.fields.iter().map(|f| type_text(src, &f.ty)).collect();
            if types.iter().any(|t| t == "WidgetId") && types.iter().any(|t| t == "SignalScope") {
                records.push(s.ident.to_string());
            }
        }
    }
    assert!(records.iter().any(|r| r == "SubtreeEntry"),
        "[w6-05b2-iii] the record scan misses `SubtreeEntry` (found {records:?}): the oracle is vacuous");
    let mut findings = Vec::new();
    for (path, src, file) in &parsed {
        if path.ends_with("openapp-widget/src/reactive_mount.rs") {
            continue;
        }
        for s in structs(file) {
            for field in &s.fields {
                let text = type_text(src, &field.ty);
                let names = idents(&text);
                if !names.iter().any(|n| MAPS.contains(n)) {
                    continue;
                }
                let holds_record = names.iter().any(|n| records.iter().any(|r| r == n));
                let holds_pair = names.contains(&"WidgetId") && names.contains(&"SignalScope");
                if holds_record || holds_pair {
                    let field_name = field
                        .ident
                        .as_ref()
                        .map(|i| i.to_string())
                        .unwrap_or_default();
                    findings.push(format!("{path}: `{}::{field_name}: {text}` is a keyed map of mounted subtrees (a second `KeyedMounts`)", s.ident));
                }
            }
        }
    }
    // A sheet's widget cells mount through the item host's rows (the one
    // keyed mount). Card `w6-05b3b`.
    let sheet = sources
        .iter()
        .find(|(p, _)| p.ends_with("openapp-widgets/src/sheet_view.rs"))
        .expect("sheet_view.rs");
    if !sheet.1.contains("ItemRows<WidgetCellKey>") {
        findings.push("openapp-widgets/src/sheet_view.rs: a sheet's widget cells do not mount through `ItemRows<WidgetCellKey>`".into());
    }
    assert!(
        findings.is_empty(),
        "[w6-05b2-iii] {} finding(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

/// ForEach's rows are `KeyedMounts` and nothing else keyed: no cache, id
/// list or key baseline of its own.
#[test]
fn for_each_keeps_no_keyed_cache_of_its_own() {
    let src = include_str!("../../../openapp-widget/src/reactive.rs");
    let file = syn::parse_file(src).expect("reactive.rs parses");
    let for_each = structs(&file)
        .into_iter()
        .find(|s| s.ident == "ForEach")
        .expect("struct ForEach");
    let types: Vec<String> = for_each
        .fields
        .iter()
        .map(|f| type_text(src, &f.ty))
        .collect();
    let mut findings = Vec::new();
    if types
        .iter()
        .filter(|t| t.starts_with("KeyedMounts<"))
        .count()
        != 1
    {
        findings.push(format!(
            "ForEach does not hold exactly one `KeyedMounts<K>` (fields: {types:?})"
        ));
    }
    // A closure field (`project`, `make_rows`) yields a sequence; it stores none.
    for t in types
        .iter()
        .filter(|t| !t.contains("Fn(") && !t.contains("FnOnce("))
    {
        let names = idents(t);
        if names.iter().any(|n| MAPS.contains(n))
            || t.contains("Vec<WidgetId>")
            || t.contains("Vec<K>")
        {
            findings.push(format!(
                "ForEach holds `{t}`: a keyed cache, id list or key baseline beside `KeyedMounts`"
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "[w6-05b2-iii] {} finding(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}
