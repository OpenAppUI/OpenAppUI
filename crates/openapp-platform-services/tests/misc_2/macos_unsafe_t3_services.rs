//! Unsafe tests T3 — the macOS URL / file-system / MIME backends driven for
//! real through their host-neutral doors (`PlatformUrlService`,
//! `PlatformFileSystemService`, `PlatformMimeService`), each asserting what the
//! OS answered. Every case is side-effect-free for the machine running it: the
//! trash case trashes (and then removes) a temp file of its own; the reveal
//! case names a path that does not exist (Finder is not activated); the URL
//! case stops at the `NSURL` bridge, before `openURL:` would launch anything.
//!
//! Module is `#[cfg(target_os = "macos")]` on its `mod` line (the doors resolve
//! to the `Noop*` backends elsewhere).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use openapp_platform::PlatformError;
use openapp_platform_services::{
    FileSystemService, MimeService, MimeType, PlatformFileSystemService, PlatformMimeService,
    PlatformUrlService, Url, UrlService,
};

/// A fresh, process-unique path in the temp dir (nothing is created).
fn temp_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("openapp-t3-{tag}-{}", std::process::id()))
}

/// A string `url::Url` accepts (`{` is not a forbidden opaque-host code point)
/// that `+[NSURL URLWithString:]` rejects (RFC 3986 hosts admit no `{`): the
/// bridge answers `nil`, and `open` must surface that, not drop the request.
#[test]
fn url_open_surfaces_an_nsurl_rejection_as_unsupported() {
    let url =
        Url::parse("openapp-t3://a{b}/probe").expect("url::Url accepts a `{` in an opaque host");
    assert!(
        url.as_str().contains('{'),
        "precondition: the `{{` reaches the bridge: {url}"
    );
    let err = PlatformUrlService::new()
        .open(&url)
        .expect_err("NSURL rejects the host");
    assert!(
        matches!(
            err,
            PlatformError::Unsupported {
                capability: "url_open_invalid_nsurl",
                ..
            }
        ),
        "got {err:?}"
    );
}

/// An unbundled test binary has no `CFBundleIdentifier`: `register_scheme` reads
/// the main bundle's identifier, finds none, and refuses — it never reaches
/// LaunchServices with an empty identity.
#[test]
fn url_register_scheme_in_an_unbundled_binary_reports_no_bundle_identifier() {
    let err = PlatformUrlService::new()
        .register_scheme("openapp-t3")
        .expect_err("an unbundled binary has no identity to register");
    assert!(
        matches!(
            err,
            PlatformError::Unsupported {
                capability: "url_register_scheme_no_bundle_identifier",
                ..
            }
        ),
        "got {err:?}"
    );
}

/// `move_to_trash` moves a real file out of its directory into the user's
/// Trash (the test removes its own file from there again); a missing path is
/// the `NSError` arm, reported as `FileSystem { operation: "move_to_trash" }`.
#[test]
fn fs_move_to_trash_moves_a_temp_file_and_reports_a_missing_one() {
    let fs = PlatformFileSystemService::new();
    let path = temp_path("trash.txt");
    std::fs::write(&path, b"openapp unsafe tests T3").expect("write the probe file");
    let trashed = fs.move_to_trash(&path);
    let in_trash = std::env::var_os("HOME").map(|home| {
        Path::new(&home)
            .join(".Trash")
            .join(path.file_name().unwrap())
    });
    let left_behind = path.exists();
    if left_behind {
        let _ = std::fs::remove_file(&path);
    }
    if let Some(in_trash) = &in_trash {
        let _ = std::fs::remove_file(in_trash);
    }
    assert!(
        trashed.is_ok(),
        "trashing an existing temp file succeeds: {trashed:?}"
    );
    assert!(!left_behind, "the file is gone from its directory");

    let missing = temp_path("trash-missing.txt");
    match fs.move_to_trash(&missing) {
        Err(PlatformError::FileSystem {
            operation: "move_to_trash",
            message,
        }) => {
            assert!(!message.is_empty(), "the NSError's description is carried")
        }
        other => panic!("trashing a missing path must be FileSystem(move_to_trash), got {other:?}"),
    }
}

/// `reveal_in_file_manager` of a path that does not exist: `selectFile:` answers
/// `false` (Finder stays where it is), and the door reports it.
#[test]
fn fs_reveal_of_a_missing_path_reports_the_refusal() {
    let missing = temp_path("reveal-missing.txt");
    match PlatformFileSystemService::new().reveal_in_file_manager(&missing) {
        Err(PlatformError::FileSystem {
            operation: "reveal",
            ..
        }) => {}
        other => panic!("revealing a missing path must be FileSystem(reveal), got {other:?}"),
    }
}

/// `from_extension` asks `UTType` for the extension's type and its preferred
/// MIME: `png` is `image/png`; an extension no type claims is `None`.
#[test]
fn mime_from_extension_maps_through_uttype() {
    let mime = PlatformMimeService::new();
    assert_eq!(
        mime.from_extension("png").as_ref().map(MimeType::as_str),
        Some("image/png")
    );
    assert_eq!(mime.from_extension("openapp-t3-unclaimed"), None);
}

/// `default_app_for` maps the MIME to an extension (`UTType`), asks the shared
/// workspace which app opens a representative file, and returns that app's
/// bundle path: every Mac has a `text/plain` handler.
#[test]
fn mime_default_app_for_plain_text_is_an_installed_app_bundle() {
    let app = PlatformMimeService::new()
        .default_app_for(&MimeType::from("text/plain"))
        .expect("macOS always has a text/plain handler");
    assert_eq!(
        app.extension().and_then(|e| e.to_str()),
        Some("app"),
        "an app bundle: {app:?}"
    );
    assert!(app.is_dir(), "the handler bundle exists on disk: {app:?}");
}
