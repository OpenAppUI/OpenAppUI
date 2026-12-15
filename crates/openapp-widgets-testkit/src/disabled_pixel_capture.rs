//! Optional evidence export for the fixed standalone disabled-pixel fixture.
//! RGBA8888 Premul bytes are recorded unchanged, never silently unpremultiplied.
//! Export adds no verdict: the original pixel assertions remain authoritative;
//! the coordinator separately compares the complete G1/G2 filename/byte sets.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

pub(super) fn record_rgba8888_premul(
    caller: &str,
    height: i32,
    sample: (i32, i32),
    bits: openapp_widget::PseudoBits,
    bytes: &[u8],
) {
    let directory = openapp_env::var_os("OPENAPP_W413_CAPTURE_DIR");
    let leg = openapp_env::var("OPENAPP_W413_CAPTURE_LEG").ok();
    let (Some(directory), Some(leg)) = (directory, leg) else {
        assert!(
            !openapp_env::configured("OPENAPP_W413_CAPTURE_DIR")
                && !openapp_env::configured("OPENAPP_W413_CAPTURE_LEG"),
            "set both w413 capture variables"
        );
        return;
    };
    assert!(
        matches!(leg.as_str(), "G1" | "G2"),
        "capture leg must be G1 or G2"
    );
    assert!(height > 0);
    assert_eq!(
        bytes.len(),
        220 * height as usize * 4,
        "complete fixed-width Premul frame"
    );
    let caller: String = caller
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = format!(
        "{caller}-h{height}-x{}-y{}-bits{bits:04x}",
        sample.0, sample.1
    );
    let target = PathBuf::from(directory).join(leg);
    std::fs::create_dir_all(&target).expect("create disabled fixture capture directory");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target.join(format!("{stem}.rgba8888-premul")))
        .expect("fresh capture file; never overwrite evidence")
        .write_all(bytes)
        .expect("write complete Premul frame");
    let metadata = format!("format=RGBA8888\nalpha=Premul\nwidth=220\nheight={height}\nscale=1\ntheme=light\nclear=10fedcff\nsample={},{}\npseudo_bits={bits}\n", sample.0, sample.1);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target.join(format!("{stem}.txt")))
        .expect("fresh capture metadata")
        .write_all(metadata.as_bytes())
        .expect("write capture metadata");
}
