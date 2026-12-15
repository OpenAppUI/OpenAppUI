//! Main-thread macOS smoke for the **G109 print seam** —
//! `crate::macos::print::MacosPrintService`.
//!
//! # Why `harness = false`
//!
//! The print operation is an AppKit surface: it decodes a PDF into an
//! `NSPDFImageRep`, wraps it in an `NSView` subclass, and builds an
//! `NSPrintOperation`. Every one of those calls is main-thread-only, and the
//! default libtest harness runs each `#[test]` on a worker thread, where
//! `MainThreadMarker::new()` returns `None`. With `harness = false` this
//! `main()` IS the process main thread, so the real construction path runs.
//! The matching `[[test]] name = "print_macos_smoke", harness = false,
//! required-features = ["__test-support"]` stanza lives in this crate's
//! `Cargo.toml`.
//!
//! # What it asserts — construction WITHOUT presenting
//!
//! It drives `macos::print::build_print_operation_probe`, which exercises the
//! REAL construction path (decode → paginating `PdfPrintView` → `NSPrintOperation`
//! over a copied `NSPrintInfo`) up to but **not** including `runOperation` — so
//! NO print dialog is ever presented and the smoke has no OS side effect. It
//! then reads back, through the operation's own view and print info:
//!
//! - `page_count` — the `knowsPageRange:` count for a hand-built ONE-page PDF is
//!   exactly 1 (proves the operation is really backed by the bytes we passed);
//! - `job_disposition` — a non-empty `NSPrintInfo::jobDisposition` (proves the
//!   copied print info is live and inspectable).
//!
//! And it asserts the honest failure floor: undecodable bytes yield
//! `PrintFailure::InvalidPdf`.
//!
//! # What it asserts — a non-interactive print run (unsafe tests T3)
//!
//! `macos::print::run_print_operation_to_pdf_file` RUNS the same operation with
//! no print panel, no progress panel and a save-to-file job disposition, so the
//! printing system calls `PdfPrintView`'s `knowsPageRange:` / `rectForPage:` /
//! `drawRect:` for real. A two-page source PDF (page 1 filled blue, page 2
//! red) must come out as a two-page PDF whose page 1 carries blue ink and no
//! red, and page 2 red and no blue: each printed page drew the source page
//! `rectForPage:` selected for it. The rasterizer is checked on the SOURCE
//! pages first, so a wrong colour is the print path's, not the probe's.
//!
//! Unlike `macos_live_services`, this smoke is NOT env-gated: constructing an
//! operation is side-effect-free, so it runs by default on a macOS session.
//! (Presenting the dialog — the one thing that WOULD need an operator — is
//! exactly what the probe stops short of, per the card.)

// Windows-port Wave 0 (build-03): the whole live binary is macOS-only, but a
// `harness = false` test target still needs a `main` on every OS or
// `cargo build --workspace --all-targets` fails off-macOS (E0601). The body
// lives in a cfg-gated module; the non-macOS `main` prints a skip and exits 0.
#[cfg(target_os = "macos")]
mod macos_only {
    use objc2::ClassType;
    use objc2_app_kit::{NSBitmapImageRep, NSImage, NSPDFImageRep};
    use objc2_foundation::{MainThreadMarker, NSData};

    use openapp_platform_services::macos::print::{
        build_print_operation_probe, run_print_operation_to_pdf_file,
    };
    use openapp_platform_services::PrintFailure;

    fn check(name: &str, cond: bool) {
        if cond {
            println!("PASS: {name}");
        } else {
            println!("FAIL: {name}");
            std::process::exit(1);
        }
    }

    /// Build a structurally-valid PDF with one 300×300 page per entry, each
    /// filled edge to edge with the given RGB (or blank for `None`), with a
    /// correct `xref` table (offsets computed here so there is no
    /// hand-counted-offset footgun). A page with no `/Contents` is a valid
    /// blank page; `NSPDFImageRep` reports `pageCount == pages.len()`.
    fn pdf_with_pages(pages: &[Option<(f32, f32, f32)>]) -> Vec<u8> {
        let n = pages.len();
        let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + i)).collect();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")),
        ];
        let mut streams = Vec::new();
        for fill in pages {
            let contents = match fill {
                Some((r, g, b)) => {
                    let id = 3 + n + streams.len();
                    streams.push(format!("{r} {g} {b} rg 0 0 300 300 re f"));
                    format!(" /Contents {id} 0 R")
                }
                None => String::new(),
            };
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Resources << >>{contents} >>"
            ));
        }
        for ops in streams {
            objects.push(format!(
                "<< /Length {} >>\nstream\n{ops}\nendstream",
                ops.len()
            ));
        }

        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n");
        // Byte offsets of each object, for the xref table.
        let mut offsets = Vec::with_capacity(objects.len());
        for (i, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, body).as_bytes());
        }
        let xref_offset = pdf.len();
        let count = objects.len() + 1; // +1 for the free object 0
        pdf.extend_from_slice(format!("xref\n0 {count}\n").as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for off in &offsets {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n")
                .as_bytes(),
        );
        pdf
    }

    /// `pdf`'s page count as `NSPDFImageRep` decodes it (`None` = undecodable).
    fn page_count(pdf: &[u8]) -> Option<isize> {
        // SAFETY: `imageRepWithData:` takes a live `&NSData` and returns `None`
        // for undecodable input; `pageCount` is a plain accessor.
        unsafe {
            NSPDFImageRep::imageRepWithData(&NSData::with_bytes(pdf)).map(|rep| rep.pageCount())
        }
    }

    /// Rasterize page `page` (0-based) of `pdf` at 72 dpi and count its
    /// clearly-blue and clearly-red pixels: `(blue, red)`.
    fn page_ink(pdf: &[u8], page: isize) -> (usize, usize) {
        // SAFETY: every call is a documented AppKit accessor / constructor on a
        // live receiver: the PDF rep decodes `pdf` and is pointed at `page`;
        // the image draws that rep (its current page) into a TIFF; the bitmap
        // rep decodes the TIFF. `bitmapData` points at `bytesPerRow ×
        // pixelsHigh` bytes owned by `bitmap`, which outlives the slice; the
        // samples are 8-bit (`bitsPerPixel == 8 × samplesPerPixel`, checked).
        unsafe {
            let rep =
                NSPDFImageRep::imageRepWithData(&NSData::with_bytes(pdf)).expect("the PDF decodes");
            rep.setCurrentPage(page);
            let image = NSImage::initWithSize(NSImage::alloc(), rep.bounds().size);
            image.addRepresentation(&rep);
            let tiff = image
                .TIFFRepresentation()
                .expect("the page rasterizes to TIFF");
            let bitmap = NSBitmapImageRep::imageRepWithData(&tiff).expect("the TIFF decodes");
            let spp = bitmap.samplesPerPixel() as usize;
            assert!(
                spp >= 3 && bitmap.bitsPerPixel() as usize == 8 * spp,
                "8-bit RGB(A) samples"
            );
            let (w, h, stride) = (
                bitmap.pixelsWide() as usize,
                bitmap.pixelsHigh() as usize,
                bitmap.bytesPerRow() as usize,
            );
            let bytes = std::slice::from_raw_parts(bitmap.bitmapData(), stride * h);
            let (mut blue, mut red) = (0, 0);
            for y in 0..h {
                for x in 0..w {
                    let px = &bytes[y * stride + x * spp..][..3];
                    let (r, g, b) = (px[0], px[1], px[2]);
                    if b > 150 && r < 100 && g < 100 {
                        blue += 1;
                    }
                    if r > 150 && g < 100 && b < 100 {
                        red += 1;
                    }
                }
            }
            (blue, red)
        }
    }

    /// TESTED-BY target for `knowsPageRange:` through the probe: a one-page PDF
    /// builds an operation whose view reports one page, and whose copied print
    /// info is live.
    fn one_page_pdf_builds_an_inspectable_operation(mtm: MainThreadMarker) {
        match build_print_operation_probe(&pdf_with_pages(&[None]), mtm) {
            Ok(probe) => {
                check(
                    "print: one-page PDF yields page_count == 1",
                    probe.page_count == 1,
                );
                check(
                    "print: the operation's print info exposes a job disposition",
                    !probe.job_disposition.is_empty(),
                );
                println!("INFO: constructed NSPrintOperation (no dialog presented): {probe:?}");
            }
            Err(e) => {
                println!("FAIL: minimal one-page PDF must build a print operation, got {e:?}");
                std::process::exit(1);
            }
        }
    }

    /// The honest floor: undecodable bytes surface `InvalidPdf`.
    fn undecodable_bytes_surface_invalid_pdf(mtm: MainThreadMarker) {
        match build_print_operation_probe(b"this is not a pdf", mtm) {
            Err(PrintFailure::InvalidPdf) => {
                check("print: undecodable bytes surface InvalidPdf", true)
            }
            other => {
                println!("FAIL: undecodable bytes must yield InvalidPdf, got {other:?}");
                std::process::exit(1);
            }
        }
    }

    /// TESTED-BY target for `PdfPrintView`'s printing callbacks: a real,
    /// non-interactive print run of a two-page PDF writes two pages
    /// (`knowsPageRange:`), each carrying ITS source page's ink
    /// (`rectForPage:` selected it, `drawRect:` drew it).
    fn two_page_pdf_prints_each_page_to_a_file(mtm: MainThreadMarker) {
        let source = pdf_with_pages(&[Some((0.0, 0.0, 1.0)), Some((1.0, 0.0, 0.0))]);
        let (src_blue, src_red) = page_ink(&source, 0);
        check(
            "rasterizer: source page 1 is blue, not red",
            src_blue > 1000 && src_red == 0,
        );
        let (src_blue, src_red) = page_ink(&source, 1);
        check(
            "rasterizer: source page 2 is red, not blue",
            src_red > 1000 && src_blue == 0,
        );

        let out = std::env::temp_dir().join(format!("openapp-t3-print-{}.pdf", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let ran = run_print_operation_to_pdf_file(&source, &out, mtm);
        check(
            "print run: the non-interactive operation ran",
            ran == Ok(true),
        );
        let printed = std::fs::read(&out).unwrap_or_default();
        let _ = std::fs::remove_file(&out);
        check(
            "print run: the job wrote a PDF file",
            printed.starts_with(b"%PDF"),
        );
        check(
            "print run: knowsPageRange: paginated TWO pages",
            page_count(&printed) == Some(2),
        );
        let (blue, red) = page_ink(&printed, 0);
        println!("INFO: printed page 1 ink blue={blue} red={red}");
        check(
            "print run: printed page 1 carries source page 1 (blue, no red)",
            blue > 1000 && red == 0,
        );
        let (blue, red) = page_ink(&printed, 1);
        println!("INFO: printed page 2 ink blue={blue} red={red}");
        check(
            "print run: printed page 2 carries source page 2 (red, no blue)",
            red > 1000 && blue == 0,
        );
    }

    pub(super) fn main() {
        // nextest / libtest `--list` protocol (REQUIRED for `harness = false`):
        // enumerate the band as ONE logical test. This binary has no ignored tests.
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--list") {
            if !args.iter().any(|a| a == "--ignored") {
                println!("print_macos_smoke: test");
            }
            return;
        }

        // `harness = false` ⇒ this main() runs on the real process main thread.
        let Some(mtm) = MainThreadMarker::new() else {
            println!("FAIL: print_macos_smoke main() is not on the AppKit main thread");
            std::process::exit(1);
        };

        one_page_pdf_builds_an_inspectable_operation(mtm);
        undecodable_bytes_surface_invalid_pdf(mtm);
        two_page_pdf_prints_each_page_to_a_file(mtm);

        println!("print_macos_smoke: all scenarios passed");
    }
}

#[cfg(target_os = "macos")]
fn main() {
    macos_only::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("SKIP: print_macos_smoke is a macOS-only live binary (AppKit main thread); nothing to run here");
}
