//! The committed public baseline (`api/openapp.txt`), read by the witnesses
//! that pin the shape of the umbrella surface.

/// Every line of the umbrella's public baseline.
pub fn lines() -> Vec<String> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The baseline lines that declare `item` (`openapp::Type::name: ...`).
pub fn declarations(item: &str) -> Vec<String> {
    let prefix = format!("{item}: ");
    lines()
        .into_iter()
        .filter(|line| line.starts_with(&prefix))
        .collect()
}
