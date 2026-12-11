//! Cargo-owned audit fixture enrollment; no tracked-file/git prerequisite.
use std::{fs, path::Path};
pub fn materialize(root: &Path) {
    let mut members = Vec::new();
    for parent in ["crates", "examples"] {
        let directory = root.join(parent);
        if !directory.is_dir() {
            continue;
        }
        for entry in fs::read_dir(directory).unwrap() {
            let member = entry.unwrap().path();
            if !member.is_dir() {
                continue;
            }
            let name = member.file_name().unwrap().to_string_lossy();
            fs::write(
                member.join("__fixture_target.rs"),
                "const _FIXTURE: ()=();\n",
            )
            .unwrap();
            fs::write(member.join("Cargo.toml"),format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\nautobins=false\n[lib]\npath='__fixture_target.rs'\n")).unwrap();
            members.push(format!("{parent}/{name}"));
        }
    }
    members.sort();
    fs::write(root.join("__fixture_target.rs"), "const _FIXTURE: ()=();\n").unwrap();
    fs::write(root.join("Cargo.toml"),format!("[package]\nname='audit-fixture-root'\nversion='0.1.0'\nedition='2024'\nautobins=false\n[lib]\npath='__fixture_target.rs'\n[workspace]\nmembers={members:?}\nresolver='2'\n")).unwrap();
}
