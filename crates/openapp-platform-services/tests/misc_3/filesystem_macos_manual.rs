//! Native macOS CI witness: a real temporary file leaves its source path
//! through the production trash service. Runs on the weekly macos-14 runner
//! with manual-tests enabled; no operator input is required by its assertions.
//! w3-17 retired the separate Finder-selection test, whose only discriminator
//! required a human to inspect Finder.

#![deny(unsafe_op_in_unsafe_fn)]

use openapp_platform_services::{FileSystemService, PlatformFileSystemService};

/// `move_to_trash` leg — the band-aid-immune filesystem-state observable.
///
/// Creates a REAL temp file, trashes it through the production
/// `MacosFileSystemService::move_to_trash` (via `NSFileManager::trashItemAtURL`),
/// and asserts (a) the call returned `Ok(())` AND (b) the source path no longer
/// exists — the file genuinely LEFT its location (it is now in `~/.Trash`). An
/// `Ok(())`-returning stub that skips the AppKit call leaves the file present →
/// the `!exists()` assertion FAILS (the AP#18 mutation this witness catches).
#[test]
fn manual_move_to_trash_removes_the_source_file() {
    // A real temp file under the OS temp dir — uniquely named so a stale prior
    // run cannot mask a no-op.
    let dir = std::env::temp_dir();
    let unique = format!(
        "openapp_p5ps10_trash_{}_{}.txt",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let path = dir.join(unique);
    std::fs::write(&path, b"p5ps-10 move_to_trash witness").expect("write the temp witness file");
    assert!(
        path.exists(),
        "precondition: the temp file exists before trashing ({path:?})"
    );

    let service = PlatformFileSystemService::new();
    let result = service.move_to_trash(&path);

    assert!(
        result.is_ok(),
        "move_to_trash must return Ok(()) on a real existing file; got {result:?}"
    );
    // THE band-aid-immune observable: the source path is GONE. A no-op stub that
    // returns Ok(()) without invoking NSFileManager leaves the file in place →
    // this FAILS (AP#18). The native service is exercised; this assertion observes source disappearance.
    assert!(
        !path.exists(),
        "after move_to_trash the source file must no longer exist (it moved to \
         the Trash); it is still present at {path:?} — the AppKit trashItemAtURL: \
         call did not run (a no-op stub). See the file rustdoc's AP#18 section."
    );

    // Best-effort cleanup of any straggler (the assertion above already proved
    // the move; this only guards against a partial-failure leaving the temp file
    // around). Ignore the error — the file is expected to be gone.
    let _ = std::fs::remove_file(&path);
}
