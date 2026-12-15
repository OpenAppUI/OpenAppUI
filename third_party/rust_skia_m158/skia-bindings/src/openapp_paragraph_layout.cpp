#include "modules/skparagraph/include/Paragraph.h"
extern "C" void C_Paragraph_layoutWithFirstLineIndent(
        skia::textlayout::Paragraph* paragraph, SkScalar width, SkScalar indent) {
    paragraph->layout(width, indent);
}

extern "C" void C_Paragraph_paintLines(
        skia::textlayout::Paragraph* paragraph, SkCanvas* canvas,
        SkScalar x, SkScalar y, size_t first, size_t count) {
    paragraph->paintLines(canvas, x, y, first, count);
}
