//! What a source scan found in each file, kept from one test process to the next.
//!
//! nextest runs every test in its own process, so tests that ask one scan of
//! the whole repository different questions each paid for the scan: about 25
//! seconds of parsing, some twenty times over. The results of a file depend on
//! nothing but its path, its text and the scanner, so they are kept under a hash of
//! those, and only files that changed are scanned again.
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{fs, fs::File, io, path::Path};

fn digest(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    format!("{:x}", hash.finalize())
}

/// `scan(path, text)` for every file of `files`, in their order.
///
/// `store` is the file to keep the results in, for one scan only. `scanner` is
/// everything the results depend on besides the file: the scanner's own source
/// text and `Cargo.lock`, for the parser's version. A store that is missing,
/// damaged or from another scanner is made again. Processes that ask at the
/// same time wait for the first one's results.
pub fn scan_files(
    store: &Path,
    scanner: &[&str],
    files: &[(String, String)],
    mut scan: impl FnMut(&str, &str) -> Value,
) -> io::Result<Vec<Value>> {
    if let Some(directory) = store.parent() {
        fs::create_dir_all(directory)?;
    }
    let lock = File::create(store.with_extension("lock"))?;
    lock.lock()?;
    let scanner = digest(scanner);
    let mut kept = fs::read(store)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(|kept| kept["scanner"] == scanner.as_str())
        .and_then(|mut kept| match kept["files"].take() {
            Value::Object(files) => Some(files),
            _ => None,
        })
        .unwrap_or_default();
    let before = kept.len();
    let mut results = Vec::with_capacity(files.len());
    let mut next = Map::new();
    let mut changed = false;
    for (path, text) in files {
        let hash = digest(&[path, text]);
        let found = match kept.remove(path) {
            Some(mut entry) if entry["hash"] == hash.as_str() => entry["found"].take(),
            _ => {
                changed = true;
                scan(path, text)
            }
        };
        next.insert(path.clone(), json!({"hash": hash, "found": &found}));
        results.push(found);
    }
    if changed || before != next.len() {
        let partial = store.with_extension("partial");
        fs::write(
            &partial,
            serde_json::to_vec(&json!({"scanner": scanner, "files": next}))?,
        )?;
        fs::rename(partial, store)?;
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, text: &str) -> (String, String) {
        (path.to_owned(), text.to_owned())
    }

    #[test]
    fn only_a_changed_file_or_another_scanner_is_scanned_again() {
        let directory = std::env::temp_dir().join(format!("openapp-scan-{}", std::process::id()));
        let store = directory.join("scan.json");
        let run = |scanner: &str, files: &[(String, String)]| {
            let mut scanned = Vec::new();
            let found = scan_files(&store, &[scanner], files, |path, text| {
                scanned.push(path.to_owned());
                json!([path, text.len()])
            })
            .unwrap();
            (scanned, found)
        };
        let first = [file("a.rs", "a"), file("b.rs", "bb")];
        let all = vec![json!(["a.rs", 1]), json!(["b.rs", 2])];
        assert_eq!(
            run("one", &first),
            (vec!["a.rs".into(), "b.rs".into()], all.clone())
        );
        assert_eq!(run("one", &first), (vec![], all.clone()));
        // A new text, and the same text under another path.
        let second = [file("a.rs", "abc"), file("c.rs", "bb")];
        assert_eq!(
            run("one", &second),
            (
                vec!["a.rs".into(), "c.rs".into()],
                vec![json!(["a.rs", 3]), json!(["c.rs", 2])]
            )
        );
        // A file that is gone is not reported, and is scanned when it is back.
        assert_eq!(run("one", &second[..1]), (vec![], vec![json!(["a.rs", 3])]));
        assert_eq!(run("one", &second).0, ["c.rs"]);
        // Another scanner, and a damaged store.
        assert_eq!(run("two", &second).0, ["a.rs", "c.rs"]);
        fs::write(&store, "{").unwrap();
        assert_eq!(run("two", &second).0, ["a.rs", "c.rs"]);
        fs::remove_dir_all(directory).unwrap();
    }
}
