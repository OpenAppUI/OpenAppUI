//! Behavioral witness — `ImageSource::url` / `ImageSource::file_url`, the
//! foreign-type-free constructors for [`ImageSource::Url`].
//!
//! WHY: the `Url` variant's payload is `url::Url`, so before these
//! constructors existed every caller that wanted a URL image source had to
//! take its own third-party `url` dependency just to build the value
//! (`examples/image-gallery` did exactly that). The constructors accept
//! plain `&str` / `&Path` and keep the error foreign-type-free (the typed
//! `ImageUrlError`, policy P5; was a bare `String` before api-h3 lane E) —
//! `url::ParseError` must NOT leak through the public surface.
//!
//! AP#18: reverting the constructors reddens every test here (E0599 — the
//! functions are the whole surface under test); weakening `url()` to skip
//! validation reddens `invalid_url_string_is_rejected`; weakening
//! `file_url()`'s absolute-path requirement reddens
//! `relative_path_is_rejected`.

#![forbid(unsafe_code)]

use std::path::Path;

use openapp_paint::{ImageSource, ImageUrlError};

/// A well-formed https URL parses, preserves its text exactly, and lands in
/// the `Url` variant (the loader's dedup key hashes `Url::as_str`, so text
/// preservation is load-bearing, not cosmetic).
#[test]
fn https_url_string_constructs_url_variant() {
    let src = ImageSource::url("https://images.example.invalid/user.png")
        .expect("well-formed https URL must parse");
    match &src {
        ImageSource::Url(u) => {
            assert_eq!(u.as_str(), "https://images.example.invalid/user.png");
        }
        other => panic!("expected ImageSource::Url, got {other:?}"),
    }
}

/// A malformed URL is rejected with a non-empty, foreign-type-free error
/// that names the offending input (the caller's only diagnostic).
#[test]
fn invalid_url_string_is_rejected() {
    let err = ImageSource::url("not a url").expect_err("garbage must not parse");
    assert!(
        matches!(&err, ImageUrlError::InvalidUrl { input, reason } if input == "not a url" && !reason.is_empty()),
        "a typed InvalidUrl naming the offending input, got: {err:?}"
    );
    assert!(
        err.to_string().contains("not a url"),
        "the message must name the offending input, got: {err}"
    );
}

/// An absolute filesystem path becomes a `file://` URL in the `Url` variant —
/// the hermetic-fixture idiom the URL image loader's own witnesses (and the
/// image-gallery example) rely on.
#[test]
fn absolute_path_constructs_file_url_variant() {
    let src = ImageSource::file_url(&std::env::temp_dir().join("openapp-fixture.png"))
        .expect("absolute path must convert");
    match &src {
        ImageSource::Url(u) => {
            assert_eq!(u.scheme(), "file");
            assert!(
                u.path().ends_with("openapp-fixture.png"),
                "file URL must carry the path, got: {u}"
            );
        }
        other => panic!("expected ImageSource::Url, got {other:?}"),
    }
}

/// A relative path cannot become a `file://` URL; the error says why.
#[test]
fn relative_path_is_rejected() {
    let err = ImageSource::file_url(Path::new("relative/fixture.png"))
        .expect_err("relative path must be rejected");
    assert_eq!(
        err,
        ImageUrlError::RelativePath {
            path: Path::new("relative/fixture.png").to_owned()
        }
    );
    assert!(
        err.to_string().contains("absolute"),
        "error must explain the absolute-path requirement, got: {err}"
    );
}
