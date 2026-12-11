//! Construction-only observation of the SAME actual native builder emissions.
//! No drawing callback, retained source copy, second model or measurement path.
//! Indentation is handled entirely by native paragraph layout.
#![forbid(unsafe_code)]
use crate::source_projection::{ProjectionBuilder, ProjectionError, SourceProjection};
use skia_safe::textlayout::ParagraphBuilder;

#[derive(Clone, Copy)]
pub(crate) enum EmissionPlan {
    /// Ordinary builder path without a source projection.
    Legacy,
    /// Observe original source and object identities without changing layout.
    Original,
}
impl EmissionPlan {
    pub(crate) fn needs_source(self) -> bool {
        !matches!(self, Self::Legacy)
    }
}

/// The existing engine remains responsible for native style and measured
/// placeholder geometry. This observer records each actual branch and verifies
/// the full emitted bytes against ParagraphBuilder::get_text before Build.
pub(crate) struct NativeEmission<'source> {
    mapping: Option<ProjectionBuilder<'source>>,
    directional_tabs: bool,
    /// The shaper's collection and its codepoint-range fallback policy,
    /// applied to every text emission (`crate::fonts::add_text_with_fallback`).
    fonts: crate::fonts::ShaperFonts,
}
impl<'source> NativeEmission<'source> {
    pub(crate) fn begin(
        builder: &mut ParagraphBuilder,
        source: &'source str,
        plan: EmissionPlan,
        directional_tabs: bool,
        fonts: &crate::fonts::ShaperFonts,
    ) -> Result<Self, ProjectionError> {
        let fonts = fonts.clone();
        if matches!(plan, EmissionPlan::Legacy) {
            return Ok(Self {
                mapping: None,
                directional_tabs: false,
                fonts,
            });
        }
        let mut result = Self {
            mapping: Some(ProjectionBuilder::new(source)?),
            directional_tabs,
            fonts,
        };
        // Tabs are paragraph-direction field separators. Restore that boundary
        // explicitly after native placeholder substitution, only on mapped RTL
        // tab paths. A leading authored object must remain first for overflow.
        if directional_tabs && !source.starts_with('\u{fffc}') {
            result.direction_boundary(builder)?;
        }
        Ok(result)
    }
    fn direction_boundary(
        &mut self,
        builder: &mut ParagraphBuilder,
    ) -> Result<(), ProjectionError> {
        if !self.directional_tabs {
            return Ok(());
        }
        let mut style = skia_safe::textlayout::TextStyle::new();
        style.set_font_size(0.0);
        builder.push_style(&style);
        builder.add_text("\u{200f}");
        builder.pop();
        self.mapping
            .as_mut()
            .ok_or(ProjectionError::IncompleteSource)?
            .push_direction_boundary();
        Ok(())
    }
    pub(crate) fn before_tab(
        &mut self,
        builder: &mut ParagraphBuilder,
    ) -> Result<(), ProjectionError> {
        self.direction_boundary(builder)
    }
    /// Emit `source` under `style`, the style the builder currently has on
    /// top of its stack.
    pub(crate) fn text(
        &mut self,
        builder: &mut ParagraphBuilder,
        style: &skia_safe::textlayout::TextStyle,
        source: &str,
        following: Option<u8>,
    ) -> Result<(), ProjectionError> {
        let actual = native_line_breaks(source, following);
        crate::fonts::add_text_with_fallback(builder, style, actual.as_ref(), &self.fonts);
        if let Some(mapping) = self.mapping.as_mut() {
            mapping.push_text(actual.as_ref())?;
        }
        Ok(())
    }
    pub(crate) fn tab(&mut self, builder: &mut ParagraphBuilder) -> Result<(), ProjectionError> {
        if let Some(mapping) = self.mapping.as_mut() {
            mapping.push_tab()?;
        }
        self.direction_boundary(builder)
    }
    pub(crate) fn object_width(&mut self, original: f32) -> Result<f32, ProjectionError> {
        Ok(original)
    }
    pub(crate) fn authored_object(&mut self) -> Result<(), ProjectionError> {
        if let Some(mapping) = self.mapping.as_mut() {
            mapping.push_authored_object()?;
        }
        Ok(())
    }
    pub(crate) fn finish(
        self,
        builder: &mut ParagraphBuilder,
    ) -> Result<Option<SourceProjection>, ProjectionError> {
        self.mapping
            .map(|mapping| mapping.finish_against(builder.get_text()))
            .transpose()
    }
}

/// Native paragraph emission treats an isolated CR as a hard break. Keep CRLF
/// intact, including a pair split by a run/language boundary. This changes no
/// original byte, scalar attribute, source index or UTF16-unit count.
pub(crate) fn native_line_breaks(source: &str, following: Option<u8>) -> std::borrow::Cow<'_, str> {
    let bytes = source.as_bytes();
    let isolated =
        |i: usize| bytes[i] == b'\r' && bytes.get(i + 1).copied().or(following) != Some(b'\n');
    if !(0..bytes.len()).any(isolated) {
        return std::borrow::Cow::Borrowed(source);
    }
    let mut native = source.to_owned().into_bytes();
    for (i, byte) in native.iter_mut().enumerate() {
        if isolated(i) {
            *byte = b'\n';
        }
    }
    std::borrow::Cow::Owned(
        String::from_utf8(native).expect("ASCII line-break substitution preserves UTF8"),
    )
}
