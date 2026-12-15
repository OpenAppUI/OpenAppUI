use std::ffi::OsStr;
use std::fs;
use std::io::{self, Cursor};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::str;

use flate2::read::GzDecoder;

use super::{binaries, env, git, utils};
use crate::build_support::{binaries_config, cargo};

/// The path of the Skia submodule, relative to this package.
const SKIA_SUBMODULE: &str = "skia";

/// Resolve the `skia/` subdirectory contents, either by checking out the submodule, or when
/// `build.rs` was invoked outside of the git repository by downloading and unpacking them from
/// GitHub.
pub fn resolve_dependencies() {
    if cargo::is_crate() {
        // In a crate.
        download_dependencies();
        return;
    }

    // Not in a crate, assuming a git repo.
    //
    // A checkout that exists is never moved: `git submodule update` would reset it to the revision
    // recorded in the repository and discard a checkout that was moved on purpose, for example to
    // the rebased tip while updating Skia to a new milestone
    // (`docs/adr/0001-a-source-build-never-moves-the-skia-submodule-checkout.md`).
    let Some(status) = submodule_status() else {
        // Git is not installed or this is not a git repository. This can happen if the repo is
        // downloaded as a ZIP archive.
        println!("`git submodule status` failed. Falling back to HTTP download");
        download_dependencies();
        return;
    };

    match status.chars().next() {
        // Initialize a missing checkout. `--depth 1` avoids fetching Skia's entire history.
        Some('-') => {
            if !update_submodule() {
                println!("`git submodule update` failed. Falling back to HTTP download");
                download_dependencies();
            }
        }
        Some('+') => {
            let (recorded, checked_out) = submodule_revisions(&status);
            cargo::warning(format!(
                "The `{SKIA_SUBMODULE}` submodule is checked out at {checked_out}, but the \
                 repository records {recorded}. Building the checkout. Run `git submodule update \
                 -- skia-bindings/{SKIA_SUBMODULE}` to check out the recorded revision."
            ));
        }
        // Up to date.
        Some(' ') => {}
        // A state that this build must not resolve, like `U` for a merge conflict.
        Some(state) => cargo::warning(format!(
            "The `{SKIA_SUBMODULE}` submodule is in the unexpected state `{state}`. Run `git \
             submodule status -- skia-bindings/{SKIA_SUBMODULE}` for details."
        )),
        None => {}
    }
}

/// Returns the first line of `git submodule status -- skia`, or `None` if git could not be run or
/// this is not a git repository. The line starts with a status character: `-` means that the
/// submodule is not checked out, a space that it matches the revision recorded in the repository,
/// and `+` that it does not.
fn submodule_status() -> Option<String> {
    let output = Command::new("git")
        .args(["submodule", "status", "--", SKIA_SUBMODULE])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        str::from_utf8(&output.stdout)
            .ok()?
            .lines()
            .next()?
            .to_owned(),
    )
}

/// Returns the revision recorded in the repository and the revision the checkout is at, taken from
/// a `git submodule status` line like `+<recorded> skia (<checked out>)`.
fn submodule_revisions(status: &str) -> (&str, &str) {
    let recorded = status
        .get(1..)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or("?");
    // The describe is everything between the first `(` and the trailing `)`; it can itself
    // contain parentheses, so it must not be split at the last one.
    let checked_out = status
        .split_once('(')
        .and_then(|(_, describe)| describe.strip_suffix(')'))
        .unwrap_or("?");
    (recorded, checked_out)
}

/// Initializes the `skia/` submodule.
fn update_submodule() -> bool {
    Command::new("git")
        .args([
            "submodule",
            "update",
            "--init",
            "--depth",
            "1",
            "--",
            SKIA_SUBMODULE,
        ])
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .is_ok_and(|status| status.success())
}

/// Downloads the `skia` from its repository.
///
/// The hashes are taken from the `Cargo.toml` section `[package.metadata]`.
fn download_dependencies() {
    let metadata = cargo::get_metadata();

    for dep in DEPENDENCIES {
        let repo_url = dep.url;
        let repo_name = dep.repo;

        let dir = PathBuf::from(repo_name);

        // If the repo is downloaded from GitHub as a ZIP archive,
        // the directories for submodules will exist but will be empty.
        // If the directory exists and is not empty,
        // assume the download has succeeded in previous build runs,
        // so we can skip it.
        if dir_not_empty(&dir) {
            continue;
        }

        // hash available?
        let (_, short_hash) = metadata
            .iter()
            .find(|(n, _)| n == repo_name)
            .expect("metadata entry not found");

        // Remove unpacking directory, GitHub will format it to repo_name-hash
        let unpack_dir = &PathBuf::from(format!("{repo_name}-{short_hash}"));
        if unpack_dir.is_dir() {
            fs::remove_dir_all(unpack_dir).unwrap();
        }

        // Download
        let archive_url = &format!("{repo_url}/{short_hash}");
        println!("DOWNLOADING: {archive_url}");
        // Codeload does not support resuming downloads.
        // See <https://github.com/rust-skia/rust-skia/issues/1213>
        let archive = utils::download(archive_url, false)
            .unwrap_or_else(|err| panic!("Failed to download {archive_url} ({err})"));

        // Unpack
        {
            let tar = GzDecoder::new(Cursor::new(archive));
            let mut archive = tar::Archive::new(tar);
            let dir = std::env::current_dir().unwrap();
            for entry in archive.entries().expect("failed to iterate over archive") {
                let mut entry = entry.unwrap();
                let path = entry.path().unwrap();
                let mut components = path.components();
                let root = components.next().unwrap();
                // skip pax headers.
                if root.as_os_str() == unpack_dir.as_os_str()
                    && (dep.path_filter)(components.as_path())
                {
                    entry.unpack_in(&dir).unwrap();
                }
            }
        }

        // Move unpack directory to the target repository directory
        fs::rename(unpack_dir, repo_name).expect("failed to move directory");
    }
}

/// Downloads the gzipped tar archive at `url` and unpacks the files that `include` selects into
/// `target`.
///
/// The paths that `include` receives and that `target` receives the files at are relative to the
/// archive's directory `root`. GitHub's archives put everything into a root directory named
/// `<repository>-<revision>`. Gitiles archives have no root directory, and their `root` is empty.
/// The `wgpu` feature downloads Dawn and the Python packages of Dawn's generator with this (see
/// `build_support/dawn.rs`).
#[cfg(feature = "wgpu")]
pub fn download_archive(url: &str, root: &str, include: impl Fn(&Path) -> bool, target: &Path) {
    println!("DOWNLOADING: {url}");
    // Neither GitHub nor Gitiles supports resuming archive downloads.
    let archive = utils::download(url, false)
        .unwrap_or_else(|err| panic!("Failed to download {url} ({err})"));

    if target.exists() {
        fs::remove_dir_all(target).unwrap();
    }
    let mut archive = tar::Archive::new(GzDecoder::new(Cursor::new(archive)));
    for entry in archive.entries().expect("failed to iterate over archive") {
        let mut entry = entry.unwrap();
        // Directories are created for the files they contain. Pax headers are no files.
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path().unwrap().into_owned();
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        if include(relative) {
            // `include` may select by leading components only, so a `..` further on could escape
            // `target`.
            assert!(
                relative
                    .components()
                    .all(|c| matches!(c, Component::Normal(_))),
                "Archive entry {} leaves the unpack directory",
                path.display()
            );
            let destination = target.join(relative);
            fs::create_dir_all(destination.parent().unwrap()).unwrap();
            entry.unpack(&destination).unwrap();
        }
    }
}

fn dir_not_empty(dir_path: &Path) -> bool {
    dir_path
        .read_dir()
        .map(|mut contents| contents.next().is_some())
        .unwrap_or(false)
}

// Specifies where to download Skia archives from.
//
// Using `codeload.github.com`, otherwise the short hash will be expanded to a full hash as the root
// directory inside the `tar.gz`, and we run into filesystem path length restrictions with Skia.
struct Dependency {
    pub repo: &'static str,
    pub url: &'static str,
    pub path_filter: fn(&Path) -> bool,
}

const DEPENDENCIES: &[Dependency] = &[Dependency {
    repo: "skia",
    url: "https://codeload.github.com/rust-skia/skia/tar.gz",
    path_filter: filter_skia,
}];

// `infra/` contains very long filenames which may hit the max path restriction on Windows.
// <https://github.com/rust-skia/rust-skia/issues/169>
fn filter_skia(p: &Path) -> bool {
    !matches!(p.components().next(),
            Some(Component::Normal(name)) if name == OsStr::new("infra"))
}

impl binaries_config::BinariesConfiguration {
    pub fn key(&self, repository_short_hash: &str) -> String {
        binaries::key(repository_short_hash, &self.features, self.skia_debug)
    }
}

/// OpenApp: the SHA-256 of every archive the default URL serves, published with
/// this crate (`skia-binaries.sha256`: the release's `<archive>.sha256` lines). A
/// download from the default URL installs only an archive whose hash is listed
/// here, so a replaced release asset never reaches a build. An archive named by
/// `SKIA_BINARIES_URL` is the caller's choice and is not checked against it.
const PINNED_ARCHIVES: &str = include_str!("../../skia-binaries.sha256");

/// The pinned SHA-256 of `skia-binaries-{key}.tar.gz`, if this crate lists it.
pub fn pinned_sha256(table: &str, key: &str) -> Option<String> {
    let file = format!("skia-binaries-{key}.tar.gz");
    table.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let (hash, name) = (parts.next()?, parts.next()?);
        (name.trim_start_matches('*') == file && hash.len() == 64).then(|| hash.to_lowercase())
    })
}

/// Returns whether the prepared download needs to be built.
pub fn try_prepare_download(binaries_config: &binaries_config::BinariesConfiguration) -> bool {
    env::force_skia_build() || {
        let force_download = env::force_skia_binaries_download();
        if let Some((tag, key)) = should_try_download_binaries(binaries_config, force_download) {
            println!("TRYING TO DOWNLOAD AND INSTALL SKIA BINARIES: {tag}/{key}");
            let custom_url = env::skia_binaries_url();
            let expected = if custom_url.is_some() {
                None
            } else {
                match pinned_sha256(PINNED_ARCHIVES, &key) {
                    Some(hash) => Some(hash),
                    None => {
                        println!(
                            "NO PINNED ARCHIVE: OpenApp publishes no prebuilt Skia for this target \
                             and feature set (key {key}); skia-binaries.sha256 lists the ones it does"
                        );
                        if force_download {
                            panic!("Downloading of binaries was forced but no archive is pinned.")
                        }
                        return true;
                    }
                }
            };
            let url = binaries::download_url(
                custom_url.unwrap_or_else(env::skia_binaries_url_default),
                tag,
                key,
            );
            println!("  FROM: {url}");
            if let Err(e) =
                download_and_install(url, &binaries_config.output_directory, expected.as_deref())
            {
                println!("DOWNLOAD AND INSTALL FAILED: {e}");
                if force_download {
                    panic!("Downloading of binaries was forced but failed.")
                }
                true
            } else {
                println!("DOWNLOAD AND INSTALL SUCCEEDED");
                false
            }
        } else {
            true
        }
    }
}

/// If the binaries should be downloaded, return the tag and key.
fn should_try_download_binaries(
    config: &binaries_config::BinariesConfiguration,
    force: bool,
) -> Option<(String, String)> {
    let tag = cargo::package_version();

    // For testing:
    if force {
        // Retrieve the hash from the repository above.
        let half_hash = git::half_hash()?;
        return Some((tag, config.key(&half_hash)));
    }

    // Building inside a crate?
    if let Ok(ref full_hash) = cargo::crate_repository_hash() {
        let half_hash = git::trim_hash(full_hash);
        return Some((tag, config.key(&half_hash)));
    }

    None
}

fn download_and_install(
    url: impl AsRef<str>,
    output_directory: &Path,
    expected_sha256: Option<&str>,
) -> io::Result<()> {
    let url = url.as_ref();
    download_and_unpack(url, output_directory, expected_sha256).or_else(|err| {
        // A stale cached download, for example one restored from an outdated CI cache, can make
        // the download fail (servers reject resuming a file that is already complete or too
        // large with HTTP 416, which newer curl versions may also silently ignore) or produce a
        // corrupt archive. Delete the cached file and retry once from scratch.
        let Some(cache_file_path) = utils::download_cache_path(url).filter(|p| p.exists()) else {
            return Err(err);
        };
        println!("DOWNLOAD OR UNPACK FAILED: {err}");
        println!("DELETING THE CACHED DOWNLOAD AND RETRYING");
        fs::remove_file(cache_file_path)?;
        download_and_unpack(url, output_directory, expected_sha256)
    })
}

fn download_and_unpack(
    url: &str,
    output_directory: &Path,
    expected_sha256: Option<&str>,
) -> io::Result<()> {
    let archive = utils::download(url, true)?;
    if let Some(expected) = expected_sha256 {
        use sha2::{Digest, Sha256};
        let actual = format!("{:x}", Sha256::digest(&archive));
        if actual != expected {
            return Err(io::Error::other(format!(
                "{url}: SHA-256 {actual}, but this crate pins {expected} (skia-binaries.sha256)"
            )));
        }
        println!("  SHA-256 MATCHES THE PINNED {expected}");
    }
    println!(
        "UNPACKING ARCHIVE INTO: {}",
        output_directory.to_str().unwrap()
    );
    binaries::unpack(Cursor::new(archive), output_directory)?;
    // TODO: verify key

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{pinned_sha256, submodule_revisions, PINNED_ARCHIVES};

    #[test]
    fn pinned_archives_are_found_by_exact_key() {
        let hash = "77a9344ae7b389ea6f8d876e285dfe443aa1b0fb1b074f936b55cf0aaeb00f93";
        let table = format!(
            "# comment\n{hash}  skia-binaries-k-aarch64-apple-darwin-textlayout.tar.gz\n\
             {}  *skia-binaries-k-x86_64-unknown-linux-gnu-textlayout.tar.gz\n\
             short  skia-binaries-k-bad.tar.gz\n",
            hash.to_uppercase()
        );
        assert_eq!(
            pinned_sha256(&table, "k-aarch64-apple-darwin-textlayout").as_deref(),
            Some(hash)
        );
        assert_eq!(
            pinned_sha256(&table, "k-x86_64-unknown-linux-gnu-textlayout").as_deref(),
            Some(hash),
            "a sha256sum binary-mode `*` and upper-case hex are accepted"
        );
        assert_eq!(pinned_sha256(&table, "k-aarch64-apple-darwin"), None, "no prefix match");
        assert_eq!(pinned_sha256(&table, "k-bad"), None, "a malformed hash pins nothing");
    }

    #[test]
    fn the_published_table_pins_every_line_it_lists() {
        let lines: Vec<&str> = PINNED_ARCHIVES
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .collect();
        assert!(!lines.is_empty());
        for line in lines {
            let name = line.split_whitespace().nth(1).expect("archive name");
            let key = name
                .strip_prefix("skia-binaries-")
                .and_then(|n| n.strip_suffix(".tar.gz"))
                .expect("skia-binaries-<key>.tar.gz");
            assert!(pinned_sha256(PINNED_ARCHIVES, key).is_some(), "{line}");
        }
    }

    #[test]
    fn submodule_revisions_are_extracted() {
        assert_eq!(
            submodule_revisions(
                "+e106ccb3fd7db69a717b44e17b32e62609f0014c skia (canvaskit/0.41.0-1949-ge106ccb3fd)"
            ),
            (
                "e106ccb3fd7db69a717b44e17b32e62609f0014c",
                "canvaskit/0.41.0-1949-ge106ccb3fd"
            )
        );
        // `git submodule status` prints no describe in parentheses when the checkout is not a
        // repository, and a describe can itself contain parentheses.
        assert_eq!(
            submodule_revisions("+e106ccb3fd7db69a717b44e17b32e62609f0014c skia"),
            ("e106ccb3fd7db69a717b44e17b32e62609f0014c", "?")
        );
        assert_eq!(
            submodule_revisions(
                "+94d221e7ab0ed48ca01f19e9eac3a09669710f20 skia (canvaskit/0.41.0-1949-ge106ccb3fd-9-g3d0a8b7c2 (dist))"
            ),
            (
                "94d221e7ab0ed48ca01f19e9eac3a09669710f20",
                "canvaskit/0.41.0-1949-ge106ccb3fd-9-g3d0a8b7c2 (dist)"
            )
        );
    }
}
