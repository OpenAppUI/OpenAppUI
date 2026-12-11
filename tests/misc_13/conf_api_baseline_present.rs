//! **`api/` holds exactly the umbrella's public-API baselines, one per
//! feature world, each non-empty** (audit stage S2, hazard A16 — the public-API ceiling; api Q).
//!
//! The release ships ONE package (owner ruling): the `openapp` umbrella is the
//! only semver boundary and the `=`-pinned sub-crates are internal, so
//! `cargo xtask api-baseline --check` (nightly rustdoc JSON) renders the
//! umbrella alone, once per feature world: `api/openapp.txt` (default) and
//! `api/openapp.<label>.txt` per row of `xtask::api_baseline::EXTRA_WORLDS`.
//! This arm is its cheap stable-toolchain shadow:
//! it reads the Cargo metadata roster (`xtask::roster`; no build, no rustdoc)
//! and fails when
//!
//! - the umbrella is not publishable, or one of its world baselines is missing;
//! - a baseline holds no item line (only `#` header lines, or nothing);
//! - any other `api/*.txt` exists: a sub-crate baseline (`api/openapp-*.txt`,
//!
//! The controls feed synthetic file sets through the same `findings` function,
//! so each failure class is shown to fire (discriminator).
//!
//! Regenerate the baselines with `cargo xtask api-baseline --write`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The umbrella: the one crate rendered, once per feature world.
const UMBRELLA: &str = "openapp";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Whether the umbrella is a publishable workspace member: the Cargo
/// metadata roster (`xtask::roster`) owns membership and the `publish` reading.
fn umbrella_publishable(root: &Path) -> bool {
    let roster = xtask::roster::load(root).expect("read Cargo roster");
    roster
        .members
        .iter()
        .any(|member| member.name == UMBRELLA && member.published)
}

/// The `api/*.txt` baselines: file name → contents.
fn baselines(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(root.join("api")) else {
        return out;
    };
    for entry in entries {
        let path = entry.expect("api entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".txt") {
            out.insert(name, std::fs::read_to_string(&path).expect("baseline text"));
        }
    }
    out
}

/// The files the renderer produces: the default world and one per
/// `EXTRA_WORLDS` row.
fn expected() -> BTreeSet<String> {
    std::iter::once(format!("{UMBRELLA}.txt"))
        .chain(
            xtask::api_baseline::EXTRA_WORLDS
                .iter()
                .map(|(label, _)| format!("{UMBRELLA}.{label}.txt")),
        )
        .collect()
}

/// Every finding of the presence contract; empty means GREEN.
fn findings(files: &BTreeMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    let expected = expected();
    for name in &expected {
        if !files.contains_key(name) {
            out.push(format!(
                "missing api/{name}: the umbrella world has no public-API baseline"
            ));
        }
    }
    for (name, text) in files {
        let stem = name.trim_end_matches(".txt");
        let krate = stem.split_once('.').map_or(stem, |(krate, _)| krate);
        if krate != UMBRELLA {
            out.push(format!("api/{name} names `{krate}`, not the umbrella: the umbrella is the one semver boundary, a sub-crate baseline is noise"));
        } else if !expected.contains(name) {
            out.push(format!(
                "api/{name} names a world the renderer does not produce"
            ));
        }
        if !text
            .lines()
            .any(|line| !line.trim().is_empty() && !line.starts_with('#'))
        {
            out.push(format!("api/{name} is empty: no public item line"));
        }
    }
    out
}

// SEAM-WITNESS-DIAGNOSTIC: reads checked-in files / the Cargo roster; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the publishable umbrella has its non-empty api/ baseline per feature world and api/ holds nothing else
#[test]
fn the_umbrella_has_a_nonempty_api_baseline_per_world() {
    let root = root();
    assert!(
        umbrella_publishable(&root),
        "the umbrella must be publishable"
    );
    let found = findings(&baselines(&root));
    assert!(
        found.is_empty(),
        "api/ does not match the umbrella's worlds; run `cargo xtask api-baseline --write` \
         (nightly) after an intentional change:\n{}",
        found.join("\n")
    );
}

// SEAM-WITNESS-DIAGNOSTIC: reads checked-in files; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=api/ holds exactly the umbrella's world baselines and no sub-crate baseline (the release ships one package)
#[test]
fn the_baselines_are_the_umbrella_worlds_only() {
    let names: BTreeSet<String> = baselines(&root()).into_keys().collect();
    let sub_crates: Vec<&String> = names
        .iter()
        .filter(|name| name.starts_with("openapp-"))
        .collect();
    assert!(sub_crates.is_empty(), "{} sub-crate baselines under api/ (the umbrella is the only semver boundary): {sub_crates:?}", sub_crates.len());
    assert_eq!(names, expected());
}

// SEAM-WITNESS-DIAGNOSTIC: feeds synthetic file sets to a pure function; no runtime toggle to revert
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the presence contract fires on a missing, an empty, a sub-crate and an unknown-world baseline and is silent on the umbrella worlds (discriminator control)
#[test]
fn presence_contract_discriminates() {
    let body = "# header\nopenapp::Thing: struct ;\n".to_string();
    let complete: BTreeMap<String, String> = expected()
        .into_iter()
        .map(|name| (name, body.clone()))
        .collect();
    assert_eq!(findings(&complete), Vec::<String>::new());

    let mut missing = complete.clone();
    missing.remove("openapp.devtools.txt");
    let found = findings(&missing);
    assert!(
        found.len() == 1 && found[0].starts_with("missing api/openapp.devtools.txt"),
        "{found:?}"
    );

    let mut empty = complete.clone();
    empty.insert("openapp.txt".into(), "# header only\n\n".into());
    let found = findings(&empty);
    assert!(
        found.len() == 1 && found[0].contains("is empty"),
        "{found:?}"
    );

    let mut sub_crate = complete.clone();
    sub_crate.insert("openapp-geo.txt".into(), body.clone());
    let found = findings(&sub_crate);
    assert!(
        found.len() == 1 && found[0].contains("not the umbrella"),
        "{found:?}"
    );

    let mut world = complete;
    world.insert("openapp.widgets.txt".into(), body);
    let found = findings(&world);
    assert!(
        found.len() == 1 && found[0].contains("world the renderer does not produce"),
        "{found:?}"
    );
}
