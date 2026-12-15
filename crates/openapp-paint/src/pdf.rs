//! Stream vector PDF pages through the existing Painter implementation.
use crate::Painter;
use openapp_geo::Size;
use std::{fmt, io};

/// Owned PDF information dictionary values.
/// These values describe the exported document and its language without changing physical page
/// geometry or native text layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PdfMetadata {
    /// Document title.
    pub title: String,
    /// Document author.
    pub author: String,
    /// Document subject.
    pub subject: String,
    /// Independent Description retained as a custom PDF information-dictionary
    /// /Description text string. None omits it; Some("") retains explicit empty.
    /// This is not a standardized viewer field or a PDF/A/XMP claim.
    pub description: Option<String>,
    /// Search keywords.
    pub keywords: String,
    /// Creating application.
    pub creator: String,
    /// Document language, such as `en` or `ar`.
    pub language: String,
}

impl PdfMetadata {
    /// Retain an independent Description without changing Subject or page
    /// content. Native text-string encoding preserves Unicode and whitespace.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The document title.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// The document author.
    pub fn with_author(mut self, author: impl Into<String>) -> Self {
        self.author = author.into();
        self
    }

    /// The document subject.
    pub fn with_subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = subject.into();
        self
    }

    /// The search keywords.
    pub fn with_keywords(mut self, keywords: impl Into<String>) -> Self {
        self.keywords = keywords.into();
        self
    }

    /// The creating application.
    pub fn with_creator(mut self, creator: impl Into<String>) -> Self {
        self.creator = creator.into();
        self
    }

    /// The document language, such as `en` or `ar`.
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = language.into();
        self
    }
}
/// Native PDF settings. Page coordinates always remain typographic points.
/// Raster resolution applies to operations requiring rasterization; text and ordinary paths retain
/// the native vector representation.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PdfOptions {
    /// Resolution for effects or source images that require native rasterization.
    /// Text and ordinary paths retain their vector representation.
    pub raster_dpi: f32,
}
impl Default for PdfOptions {
    fn default() -> Self {
        Self { raster_dpi: 144.0 }
    }
}
impl PdfOptions {
    /// The resolution for operations that need native rasterization.
    pub const fn with_raster_dpi(mut self, raster_dpi: f32) -> Self {
        self.raster_dpi = raster_dpi;
        self
    }
}
/// An export failure. A failed writer may contain partial output.
/// Backend, page geometry, drawing and transport failures remain distinguishable, and I/O errors
/// retain the original writer failure.
#[derive(Debug)]
pub enum PdfError {
    /// Build with the `pdf` feature to enable the native PDF backend.
    BackendUnavailable,
    /// An empty page list cannot produce a valid document.
    EmptyDocument,
    /// The zero-based page has nonpositive or nonfinite physical dimensions.
    InvalidPageSize(usize),
    /// Raster DPI must be finite and positive.
    InvalidRasterDpi,
    /// The native backend refused a document or page canvas.
    NativeCreationFailed(Option<usize>),
    /// A drawing operation cannot be represented by this export profile.
    DrawingFailed {
        /// Zero-based physical page.
        page: usize,
        /// Unsupported operation or invalid state.
        operation: &'static str,
    },
    /// The caller refused to render a prepared page.
    RenderFailed(usize),
    /// A Rust drawing callback panicked; the native document was aborted.
    RenderPanicked(usize),
    /// The first original writer error, including a final flush failure.
    Io(io::Error),
}
impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendUnavailable => f.write_str("PDF backend is not enabled"),
            Self::EmptyDocument => f.write_str("PDF needs at least one page"),
            Self::InvalidPageSize(page) => {
                write!(f, "invalid physical dimensions for PDF page {page}")
            }
            Self::InvalidRasterDpi => f.write_str("PDF raster DPI must be finite and positive"),
            Self::NativeCreationFailed(page) => write!(f, "native PDF creation failed at {page:?}"),
            Self::DrawingFailed { page, operation } => {
                write!(f, "PDF page {page} cannot render {operation}")
            }
            Self::RenderFailed(page) => write!(f, "PDF page {page} was not rendered"),
            Self::RenderPanicked(page) => write!(f, "PDF page {page} drawing callback panicked"),
            Self::Io(error) => write!(f, "PDF writer failed: {error}"),
        }
    }
}
impl std::error::Error for PdfError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}
/// Successfully closed page count; no writer success is inferred before flush.
/// A successful report is returned only after all requested pages close and the output writer
/// flushes successfully.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PdfReport {
    /// Number of completed physical pages.
    pub pages: usize,
}

/// Encode physical pages using the same Painter operations as the screen.
/// The callback receives no native canvas or window capability. Unsupported
/// operations and transport failures return errors; callers that need atomic
/// publication can write to a temporary destination before publishing it.
pub fn encode_pdf<W: io::Write>(
    writer: &mut W,
    pages: &[Size],
    metadata: &PdfMetadata,
    options: PdfOptions,
    paint: impl FnMut(usize, &mut dyn Painter) -> Result<(), PdfError>,
) -> Result<PdfReport, PdfError> {
    if pages.is_empty() {
        return Err(PdfError::EmptyDocument);
    }
    if !options.raster_dpi.is_finite() || options.raster_dpi <= 0.0 {
        return Err(PdfError::InvalidRasterDpi);
    }
    for (page, size) in pages.iter().enumerate() {
        if !size.width.is_finite()
            || !size.height.is_finite()
            || size.width <= 0.0
            || size.height <= 0.0
        {
            return Err(PdfError::InvalidPageSize(page));
        }
    }
    #[cfg(feature = "pdf")]
    {
        native_encode(writer, pages, metadata, options, paint)
    }
    #[cfg(not(feature = "pdf"))]
    {
        let _ = (writer, metadata, paint);
        Err(PdfError::BackendUnavailable)
    }
}

#[cfg(feature = "pdf")]
fn native_encode<W: io::Write>(
    writer: &mut W,
    pages: &[Size],
    metadata: &PdfMetadata,
    options: PdfOptions,
    mut paint: impl FnMut(usize, &mut dyn Painter) -> Result<(), PdfError>,
) -> Result<PdfReport, PdfError> {
    let native = skia_safe::pdf::Metadata {
        title: metadata.title.clone(),
        author: metadata.author.clone(),
        subject: metadata.subject.clone(),
        description: metadata.description.clone(),
        keywords: metadata.keywords.clone(),
        creator: metadata.creator.clone(),
        lang: metadata.language.clone(),
        raster_dpi: Some(options.raster_dpi),
        ..Default::default()
    };
    let mut checked = crate::pdf_checked_writer::PdfCheckedWriter::new(writer);
    let render = (|| {
        let mut document = skia_safe::pdf::try_new_document(&mut checked, Some(&native))
            .ok_or(PdfError::NativeCreationFailed(None))?;
        for (page, size) in pages.iter().enumerate() {
            let mut opened = match document.try_begin_page((size.width, size.height), None) {
                Ok(opened) => opened,
                Err(document) => {
                    document.abort();
                    return Err(PdfError::NativeCreationFailed(Some(page)));
                }
            };
            let result = {
                let mut painter = crate::SkiaPainter::for_pdf(opened.canvas(), *size);
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| paint(page, &mut painter)))
                    .unwrap_or(Err(PdfError::RenderPanicked(page)))
                    .and_then(|()| {
                        painter
                            .finish_pdf_page()
                            .map_err(|operation| PdfError::DrawingFailed { page, operation })
                    })
            };
            if let Err(error) = result {
                opened.abort();
                return Err(error);
            }
            document = opened.end_page();
        }
        document.close();
        Ok(PdfReport { pages: pages.len() })
    })();
    // The native document and stream have dropped; this returns the original
    // first transport error even if native close reduced it to a boolean.
    checked.finish().map_err(PdfError::Io)?;
    render
}

#[cfg(test)]
#[path = "pdf_api_checks.rs"]
mod api_checks;
