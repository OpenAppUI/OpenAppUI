//! Optional byte evidence for w4-14's existing pixel helper consumers.
//! Different test binaries use different adapters from this private module.
#![allow(dead_code)]

use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

fn record(label: &str, representation: &str, width: usize, height: usize, bytes: &[u8]) {
    let directory = std::env::var_os("OPENAPP_W414_CAPTURE_DIR");
    let leg = std::env::var("OPENAPP_W414_CAPTURE_LEG").ok();
    let (Some(directory), Some(leg)) = (directory, leg) else {
        assert!(
            !openapp_env::configured("OPENAPP_W414_CAPTURE_DIR")
                && !openapp_env::configured("OPENAPP_W414_CAPTURE_LEG"),
            "set both w414 capture variables"
        );
        return;
    };
    assert!(
        matches!(leg.as_str(), "G1" | "G2"),
        "capture leg must be G1 or G2"
    );
    let label: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let target = PathBuf::from(directory).join(leg);
    std::fs::create_dir_all(&target).expect("create w414 capture directory");
    let stem = format!("{label}.{representation}");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target.join(format!("{stem}.bin")))
        .expect("fresh capture path; never overwrite evidence")
        .write_all(bytes)
        .expect("write original helper input bytes");
    let metadata = format!(
        "representation={representation}\nwidth={width}\nheight={height}\nbytes={}\n",
        bytes.len()
    );
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target.join(format!("{stem}.txt")))
        .expect("fresh capture metadata")
        .write_all(metadata.as_bytes())
        .expect("write capture metadata");
}

/// Observe the original Fn predicate's full row-major stream, without rereading
/// the surface or changing the predicate's invocation count or result.
pub(super) fn with_rgba8888_unpremul_count(
    label: &str,
    width: i32,
    height: i32,
    predicate: impl Fn(u8, u8, u8, u8) -> bool,
    count: impl FnOnce(&dyn Fn(u8, u8, u8, u8) -> bool) -> u32,
) -> u32 {
    if !openapp_env::configured("OPENAPP_W414_CAPTURE_DIR")
        && !openapp_env::configured("OPENAPP_W414_CAPTURE_LEG")
    {
        return count(&predicate);
    }
    let pixels = RefCell::new(Vec::new());
    let result = count(&|r, g, b, a| {
        pixels.borrow_mut().extend_from_slice(&[r, g, b, a]);
        predicate(r, g, b, a)
    });
    let pixels = pixels.into_inner();
    assert!(width > 0 && height > 0);
    assert_eq!(
        pixels.len(),
        width as usize * height as usize * 4,
        "one predicate call per pixel"
    );
    record(
        label,
        "rgba8888-unpremul",
        width as usize,
        height as usize,
        &pixels,
    );
    result
}

/// Serialize numeric softbuffer words in explicit little-endian order. This
/// never interprets them as RGBA or changes the slice given to the counter.
pub(super) fn with_softbuffer_words(
    label: &str,
    words: &[u32],
    count: impl FnOnce(&[u32]) -> usize,
) -> usize {
    if !openapp_env::configured("OPENAPP_W414_CAPTURE_DIR")
        && !openapp_env::configured("OPENAPP_W414_CAPTURE_LEG")
    {
        return count(words);
    }
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    record(label, "softbuffer-u32-le", words.len(), 1, &bytes);
    count(words)
}
