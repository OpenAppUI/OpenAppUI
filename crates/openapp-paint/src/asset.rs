//! Named application assets over the existing image and icon decoders.
use crate::{Icon, Image, ImageSource};
use std::sync::Arc;

/// Embedded bytes with a diagnostic name and optional development source.
/// Construct with [`crate::app_asset!`] to check existence at compile time.
/// Decoding remains fallible: embedding bytes does not validate their format.
#[derive(Clone, Copy)]
pub struct AppAsset {
    name: &'static str,
    bytes: &'static [u8],
    development_path: Option<&'static str>,
}
impl AppAsset {
    /// Declare an embedded asset, optionally backed by a development file.
    pub const fn new(
        name: &'static str,
        bytes: &'static [u8],
        development_path: Option<&'static str>,
    ) -> Self {
        Self {
            name,
            bytes,
            development_path,
        }
    }
    /// Stable application-defined name used in decode failures.
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// Embedded release payload, also useful for bundling arbitrary files.
    pub fn bytes(&self) -> &'static [u8] {
        self.bytes
    }
    /// The source an image widget loads this asset from.
    ///
    /// When the asset has a development path and that file exists on this
    /// machine, the answer is [`ImageSource::Path`], which lets an image
    /// widget reload the file as it is edited. Otherwise it is
    /// [`ImageSource::Bytes`] over the embedded payload: a release build (no
    /// development path), and a debug build that runs where the source tree
    /// is not (another machine, a moved checkout), still show the image and
    /// need no working directory.
    pub fn image_source(&self) -> ImageSource {
        match self.development_path {
            Some(path) if std::path::Path::new(path).is_file() => ImageSource::Path(path.into()),
            _ => ImageSource::Bytes(Arc::from(self.bytes)),
        }
    }
    /// Validate/decode the embedded image through the ordinary decoder.
    pub fn image(&self) -> Result<Image, AppAssetError> {
        ImageSource::Bytes(Arc::from(self.bytes))
            .decode()
            .map_err(|e| self.error(e))
    }
    /// Decode a template SVG icon through the ordinary vector-icon decoder.
    ///
    /// The result is this crate's [`Icon`], the decoded SVG resource. The
    /// `openapp` crate exports it as `PaintIcon` (its own `Icon` is the
    /// widget that displays one), and it is what the `icon(..)` builder and
    /// the widgets' `.icon(..)` setters take.
    pub fn icon(&self) -> Result<Icon, AppAssetError> {
        Icon::template(self.bytes).map_err(|e| self.error(e))
    }
    fn error(&self, error: impl std::fmt::Display) -> AppAssetError {
        AppAssetError {
            name: self.name,
            message: error.to_string(),
        }
    }
}

/// Why an [`AppAsset`] failed to decode: the application-defined asset name plus
/// the underlying image or icon decoder's diagnostic, so the failing resource is
/// named in logs without a file path.
#[derive(Debug)]
#[non_exhaustive]
pub struct AppAssetError {
    /// Application-defined identifier.
    pub name: &'static str,
    /// Underlying decoder's diagnostic.
    pub message: String,
}
impl std::fmt::Display for AppAssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "asset '{}': {}", self.name, self.message)
    }
}
impl std::error::Error for AppAssetError {}

/// Declare an application asset relative to its Cargo manifest. Missing files
/// fail compilation via include_bytes. Every build embeds the bytes. A debug
/// build also records the file's absolute path and reads the file while it
/// exists, for image hot reload ([`AppAsset::image_source`]); a release build
/// contains no development-path reference.
///
/// The macro is the same one at `openapp::app_asset!` and expands to an
/// [`AppAsset`], the type `openapp::AppAsset` names.
///
/// ```ignore
/// const LOGO: openapp::AppAsset = openapp::app_asset!("brand.logo", "assets/logo.svg");
/// let icon = LOGO.icon()?;
/// ```
#[macro_export]
macro_rules! app_asset {
    ($name:literal, $path:literal) => {{
        #[cfg(debug_assertions)]
        const DEVELOPMENT_PATH: Option<&str> =
            Some(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path));
        #[cfg(not(debug_assertions))]
        const DEVELOPMENT_PATH: Option<&str> = None;
        $crate::AppAsset::new(
            $name,
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path)),
            DEVELOPMENT_PATH,
        )
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_errors_and_source_selection() {
        let asset = AppAsset::new("broken.logo", b"not svg", None);
        assert!(asset
            .icon()
            .err()
            .unwrap()
            .to_string()
            .contains("broken.logo"));
        assert!(matches!(asset.image_source(), ImageSource::Bytes(_)));
        let dev = AppAsset::new(
            "manifest",
            b"bytes",
            Some(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")),
        );
        assert!(matches!(dev.image_source(), ImageSource::Path(_)));
        assert_eq!(dev.bytes(), b"bytes");
    }
    /// A debug build keeps the development path in the binary. On a machine
    /// that does not have the source tree the embedded bytes are the image.
    #[test]
    fn a_development_path_that_is_not_on_this_machine_falls_back_to_the_bytes() {
        let moved = AppAsset::new(
            "logo",
            b"bytes",
            Some("/nonexistent/build/machine/assets/logo.png"),
        );
        match moved.image_source() {
            ImageSource::Bytes(bytes) => assert_eq!(&*bytes, b"bytes"),
            other => panic!("expected the embedded bytes, got {other:?}"),
        }
    }
}
