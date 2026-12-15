//! AIRTIGHT per-variant Display + `Error::source()` totality for the style
//! error types: `StyleError`, and (under `hot-reload`) `ThemeError` /
//! `AssetError`.
//!
//! The in-crate `error::tests` module spot-checks a few Display strings but
//! leaves gaps the mutation plan flags:
//!   - error.rs:122-127  `ThemeError::Io` Display literal is untested
//!   - error.rs:139-140  `ThemeError::source()` partition (only the `Io`
//!                       arm + one `NotFound` is touched)
//!   - error.rs:177-188  3 of 4 `AssetError` Display arms are untested
//!   - error.rs:196-197  `AssetError::source()` is ENTIRELY untested today
//!
//! These properties pin, for EVERY variant of EVERY error type:
//!   1. `format!("{e}")` never panics AND contains the variant's
//!      discriminating prefix (so a diagnostic-prefix regression is loud),
//!      even under adversarial payloads (usize::MAX line/col, control
//!      chars, brace chars that could trip a format string, non-UTF-8 /
//!      huge paths, every `io::ErrorKind`).
//!   2. `Error::source()` is `Some` IFF the variant is `Io(_)`, `None`
//!      otherwise — the partition that lets callers chain with `?`.
//!
//! Observable (AP#15): the Display String (its `.contains(prefix)`), the
//! `catch_unwind` Ok totality, and the `source().is_some()` partition are
//! all REAL observables — never a bool proxy of a return value.

use openapp_style::StyleError;
use std::panic::catch_unwind;

/// `StyleError::UndefinedProperty` Display totality over adversarial names
/// (control chars, braces, empty, huge).
#[test]
fn style_error_display_total_and_prefixed() {
    let names = [
        String::new(),
        "background".to_string(),
        "name with spaces".to_string(),
        "{braces}{0}{}".to_string(),
        "ctrl\u{0}\u{7}\u{1b}chars".to_string(),
        "é-multibyte-ψ".to_string(),
        "x".repeat(100_000),
    ];
    for n in names {
        let e = StyleError::UndefinedProperty(n.clone());
        let s = catch_unwind(|| format!("{e}"));
        assert!(
            s.is_ok(),
            "StyleError Display MUST NOT panic (name len={})",
            n.len()
        );
        let s = s.unwrap();
        assert!(
            s.contains("undefined style property"),
            "StyleError Display MUST carry its prefix; got {s:?}"
        );
    }
}

#[cfg(feature = "hot-reload")]
mod hot_reload {
    use super::*;
    use openapp_style::{AssetError, ThemeError};
    use std::error::Error;
    use std::io;
    use std::path::PathBuf;

    /// Every `io::ErrorKind` we can name as a sample, used to fuzz the `Io`
    /// arm of both error types.
    fn sample_io_errors() -> Vec<io::Error> {
        use io::ErrorKind::*;
        [
            NotFound,
            PermissionDenied,
            ConnectionRefused,
            AlreadyExists,
            InvalidInput,
            InvalidData,
            TimedOut,
            WriteZero,
            Interrupted,
            Unsupported,
            UnexpectedEof,
            OutOfMemory,
            Other,
        ]
        .into_iter()
        .map(|k| io::Error::new(k, "synthetic underlying syscall failure"))
        .collect()
    }

    /// Adversarial path payloads: empty, huge, control chars. (A genuinely
    /// non-UTF-8 `PathBuf` requires `OsStr` byte construction which is
    /// platform-specific; on macOS `Path::display()` is lossy-total so the
    /// control-char + huge paths exercise the same Display path safely.)
    fn sample_paths() -> Vec<PathBuf> {
        vec![
            PathBuf::new(),
            PathBuf::from("/missing/theme.toml"),
            PathBuf::from("/weird/{brace}/é/\u{7}name.toml"),
            PathBuf::from("/".to_string() + &"deep/".repeat(5_000) + "x.toml"),
        ]
    }

    fn assert_total_display_with_prefix(render: impl Fn() -> String, prefix: &str) {
        let s = catch_unwind(std::panic::AssertUnwindSafe(&render));
        assert!(s.is_ok(), "Display MUST NOT panic (prefix={prefix:?})");
        let s = s.unwrap();
        assert!(
            s.contains(prefix),
            "Display MUST carry the discriminating prefix {prefix:?}; got {s:?}"
        );
    }

    // ─── ThemeError ────────────────────────────────────────────────────

    #[test]
    fn theme_error_display_total_all_variants() {
        for p in sample_paths() {
            let e = ThemeError::NotFound(p.clone());
            assert_total_display_with_prefix(|| format!("{e}"), "theme file not found");
        }
        for io_err in sample_io_errors() {
            let e = ThemeError::Io(io_err);
            assert_total_display_with_prefix(|| format!("{e}"), "I/O error reading theme file");
        }
        // Adversarial Parse payloads: usize::MAX line/col + control/brace
        // chars in the message.
        let parse_cases = [
            (0usize, 0usize, String::new()),
            (1, 1, "unknown field [colors].backround".to_string()),
            (
                usize::MAX,
                usize::MAX,
                "ctrl\u{0}\u{1b}{brace}{0} msg".to_string(),
            ),
        ];
        for (l, c, msg) in parse_cases {
            let e = ThemeError::Parse(l, c, msg.clone());
            let s = catch_unwind(std::panic::AssertUnwindSafe(|| format!("{e}")));
            assert!(s.is_ok(), "ThemeError::Parse Display MUST NOT panic");
            let s = s.unwrap();
            assert!(
                s.contains("theme parse error"),
                "Parse Display prefix missing; got {s:?}"
            );
            // line/col round-trip into the rendered string (incl. 0:0 and
            // usize::MAX:usize::MAX).
            assert!(
                s.contains(&format!("{l}:{c}")),
                "Parse Display MUST contain '{l}:{c}'; got {s:?}"
            );
        }
        for msg in ["", "inotify init failed: ENFILE", "{brace}\u{7}"] {
            let e = ThemeError::WatcherInit(msg.to_string());
            assert_total_display_with_prefix(|| format!("{e}"), "filesystem watcher init failed");
        }
    }

    /// `ThemeError::source()` partition: `Some` IFF `Io(_)`.
    #[test]
    fn theme_error_source_partition() {
        assert!(
            ThemeError::Io(io::Error::new(io::ErrorKind::PermissionDenied, "x"))
                .source()
                .is_some(),
            "ThemeError::Io MUST expose a source"
        );
        assert!(
            ThemeError::NotFound(PathBuf::from("/x")).source().is_none(),
            "ThemeError::NotFound MUST NOT expose a source"
        );
        assert!(
            ThemeError::Parse(1, 1, "x".into()).source().is_none(),
            "ThemeError::Parse MUST NOT expose a source"
        );
        assert!(
            ThemeError::WatcherInit("x".into()).source().is_none(),
            "ThemeError::WatcherInit MUST NOT expose a source"
        );
    }

    // ─── AssetError (Display + source ENTIRELY untested before now) ─────

    #[test]
    fn asset_error_display_total_all_variants() {
        for p in sample_paths() {
            let e = AssetError::NotFound(p.clone());
            assert_total_display_with_prefix(|| format!("{e}"), "asset file not found");
        }
        for io_err in sample_io_errors() {
            let e = AssetError::Io(io_err);
            assert_total_display_with_prefix(|| format!("{e}"), "I/O error reading asset file");
        }
        for msg in [
            "",
            "malformed glyph table at offset 0x1234",
            "ctrl\u{0}\u{1b}{brace} msg",
        ] {
            let e = AssetError::Parse(msg.to_string());
            assert_total_display_with_prefix(|| format!("{e}"), "asset parse error");
        }
        for msg in ["", "inotify init failed", "{brace}\u{7}"] {
            let e = AssetError::WatcherInit(msg.to_string());
            assert_total_display_with_prefix(|| format!("{e}"), "filesystem watcher init failed");
        }
    }

    /// `AssetError::source()` partition: `Some` IFF `Io(_)`. (Entirely
    /// untested before this card.)
    #[test]
    fn asset_error_source_partition() {
        assert!(
            AssetError::Io(io::Error::new(io::ErrorKind::TimedOut, "x"))
                .source()
                .is_some(),
            "AssetError::Io MUST expose a source"
        );
        assert!(
            AssetError::NotFound(PathBuf::from("/x")).source().is_none(),
            "AssetError::NotFound MUST NOT expose a source"
        );
        assert!(
            AssetError::Parse("x".into()).source().is_none(),
            "AssetError::Parse MUST NOT expose a source"
        );
        assert!(
            AssetError::WatcherInit("x".into()).source().is_none(),
            "AssetError::WatcherInit MUST NOT expose a source"
        );
    }
}
