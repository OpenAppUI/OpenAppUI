//! Native document canvas state used by the ordinary Skia painter.
use skia_safe::{Canvas, Rect};
pub(super) struct VectorPage<'a> {
    pub(super) canvas: &'a Canvas,
    pub(super) error: Option<&'static str>,
    layers: Vec<usize>,
    clips: Vec<(usize, Rect)>,
    entry: usize,
}
impl<'a> VectorPage<'a> {
    #[cfg(feature = "pdf")]
    pub(super) fn new(canvas: &'a Canvas, size: openapp_geo::Size) -> Self {
        let entry = canvas.save_count();
        // PDF devices can have an initial DPI matrix. All tracked clips live
        // in device coordinates, including the physical page's first clip.
        let (page_clip, _) = canvas.local_to_device_as_3x3().map_rect(Rect::from_xywh(
            0.0,
            0.0,
            size.width,
            size.height,
        ));
        Self {
            canvas,
            error: None,
            layers: Vec::new(),
            clips: vec![(entry, page_clip)],
            entry,
        }
    }
    pub(super) fn reject(&mut self, operation: &'static str) {
        self.error.get_or_insert(operation);
    }
    pub(super) fn push_layer(&mut self, opacity: f32) {
        let opacity = if opacity.is_finite() && (0.0..=1.0).contains(&opacity) {
            opacity
        } else {
            self.reject("invalid layer opacity");
            1.0
        };
        let depth = self.canvas.save_layer_alpha_f(None, opacity);
        self.layers.push(depth);
    }
    pub(super) fn pop_layer(&mut self) {
        match self.layers.pop() {
            Some(depth) => {
                self.canvas.restore_to_count(depth);
                self.restored();
            }
            None => self.reject("unbalanced opacity layer"),
        }
    }
    pub(super) fn restored(&mut self) {
        let depth = self.canvas.save_count();
        while self.clips.last().is_some_and(|&(saved, _)| saved > depth) {
            self.clips.pop();
        }
        if depth < self.entry {
            self.reject("restore escaped page state");
        }
    }
    pub(super) fn clip(&mut self, rect: Rect) {
        let matrix = self.canvas.local_to_device_as_3x3();
        if !matrix.rect_stays_rect() {
            self.reject("nonrectangular export clip transform");
            return;
        }
        let (rect, _) = matrix.map_rect(rect);
        let prior = self.clips.last().map(|&(_, rect)| rect).unwrap_or_default();
        let mut clipped = prior;
        if !clipped.intersect(rect) {
            clipped = Rect::new_empty();
        }
        let rect = clipped;
        let depth = self.canvas.save_count();
        if self.clips.last().is_some_and(|&(saved, _)| saved == depth) {
            self.clips.pop();
        }
        self.clips.push((depth, rect));
    }
    pub(super) fn annotate(&mut self, mut rect: Rect, url: &str) {
        let Ok(url) = std::ffi::CString::new(url) else {
            self.reject("link URL contains NUL");
            return;
        };
        let matrix = self.canvas.local_to_device_as_3x3();
        if !matrix.rect_stays_rect() {
            self.reject("nonrectangular link transform");
            return;
        }
        let Some(inverse) = matrix.invert() else {
            self.reject("singular link transform");
            return;
        };
        let Some(&(_, clip)) = self.clips.last() else {
            return;
        };
        let (clip, _) = inverse.map_rect(clip);
        if rect.intersect(clip) {
            self.canvas
                .annotate_rect_with_url(rect, &skia_safe::Data::new_copy(url.as_bytes_with_nul()));
        }
    }
    pub(super) fn destination_link(&mut self, mut rect: Rect, destination: crate::PdfDestination) {
        let matrix = self.canvas.local_to_device_as_3x3();
        if !matrix.rect_stays_rect() {
            self.reject("nonrectangular destination link transform");
            return;
        }
        let Some(inverse) = matrix.invert() else {
            self.reject("singular destination link transform");
            return;
        };
        let Some(&(_, clip)) = self.clips.last() else {
            return;
        };
        let (clip, _) = inverse.map_rect(clip);
        if rect.intersect(clip) {
            let name = std::ffi::CString::new(destination.annotation_name())
                .expect("native destination name");
            self.canvas.annotate_link_to_destination(
                rect,
                &skia_safe::Data::new_copy(name.as_bytes_with_nul()),
            );
        }
    }
    pub(super) fn destination(
        &mut self,
        point: skia_safe::Point,
        destination: crate::PdfDestination,
    ) {
        let name =
            std::ffi::CString::new(destination.annotation_name()).expect("native destination name");
        self.canvas.annotate_named_destination(
            point,
            &skia_safe::Data::new_copy(name.as_bytes_with_nul()),
        );
    }
    #[cfg(feature = "pdf")]
    pub(super) fn finish(&mut self) -> Result<(), &'static str> {
        if !self.layers.is_empty() || self.canvas.save_count() != self.entry {
            self.reject("unbalanced page state");
        }
        self.canvas.restore_to_count(self.entry);
        self.layers.clear();
        self.error.map_or(Ok(()), Err)
    }
}
