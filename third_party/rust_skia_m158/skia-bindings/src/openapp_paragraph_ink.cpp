// Conservative bounds of the same native paragraph drawing program.
// Reuses exact pinned ParagraphPainter callbacks to measure native operations
// before the existing ParagraphRecorder records them. No receiving canvas.
#include "include/core/SkBlurTypes.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkPath.h"
#include "include/core/SkTextBlob.h"
#include "modules/skparagraph/include/Paragraph.h"
#include "modules/skparagraph/include/ParagraphPainter.h"
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <variant>
#include <vector>

namespace {
using skia::textlayout::ParagraphPainter;
// Primitive status only; private C++ layouts never enter generated bindings.
enum class InkStatus : uint8_t {
    Ok = 0,
    InvalidInput = 1,
    UnsupportedPaint = 2,
    NonFinite = 3,
    UnbalancedState = 4,
    NativeOwnerMismatch = 5,
};
struct Translation { SkScalar x = 0, y = 0; };
class NativeInkCollector final : public ParagraphPainter {
public:
    void drawTextBlob(const sk_sp<SkTextBlob>& blob, SkScalar x, SkScalar y,
                      const SkPaintOrID& paint) override {
        const auto* value = std::get_if<SkPaint>(&paint);
        if (!value) { fail(InkStatus::UnsupportedPaint); return; }
        text(blob, x, y, *value);
    }
    void drawTextShadow(const sk_sp<SkTextBlob>& blob, SkScalar x, SkScalar y,
                        SkColor color, SkScalar blurSigma) override {
        // Exact CanvasParagraphPainter::drawTextShadow policy at pinned3f465e.
        if (!std::isfinite(blurSigma) || blurSigma < 0) {
            fail(InkStatus::NonFinite); return;
        }
        SkPaint paint;
        paint.setColor(color);
        if (blurSigma != 0) {
            auto filter = SkMaskFilter::MakeBlur(kNormal_SkBlurStyle, blurSigma, false);
            if (!filter) { fail(InkStatus::UnsupportedPaint); return; }
            paint.setMaskFilter(std::move(filter));
        }
        text(blob, x, y, paint);
    }
    void drawRect(const SkRect& rect, const SkPaintOrID& paint) override {
        const auto* value = std::get_if<SkPaint>(&paint);
        if (!value) { fail(InkStatus::UnsupportedPaint); return; }
        shape(rect, *value);
    }
    void drawFilledRect(const SkRect& rect, const DecorationStyle& style) override {
        SkPaint paint(style.skPaint());
        paint.setStroke(false); // Same CanvasParagraphPainter operation.
        shape(rect, paint);
    }
    void drawPath(const SkPath& path, const DecorationStyle& style) override {
        if (path.isInverseFillType()) { fail(InkStatus::UnsupportedPaint); return; }
        shape(path.getBounds(), style.skPaint());
    }
    void drawLine(SkScalar x0, SkScalar y0, SkScalar x1, SkScalar y1,
                  const DecorationStyle& style) override {
        if (!std::isfinite(x0) || !std::isfinite(y0) ||
            !std::isfinite(x1) || !std::isfinite(y1)) {
            fail(InkStatus::NonFinite); return;
        }
        // Keep a zero-height horizontal line until the stroke is expanded.
        shape(SkRect::MakeLTRB(std::min(x0,x1),std::min(y0,y1),
                               std::max(x0,x1),std::max(y0,y1)),style.skPaint());
    }
    void clipRect(const SkRect& rect) override {
        if (!rect.isFinite()) fail(InkStatus::NonFinite);
        // Ignoring a clip conservatively enlarges bounds; it never drops ink.
    }
    void translate(SkScalar dx, SkScalar dy) override {
        if (!std::isfinite(dx) || !std::isfinite(dy)) {
            fail(InkStatus::NonFinite); return;
        }
        current.x += dx; current.y += dy;
        if (!std::isfinite(current.x) || !std::isfinite(current.y)) fail(InkStatus::NonFinite);
    }
    void save() override { stack.push_back(current); }
    void restore() override {
        if (stack.empty()) { fail(InkStatus::UnbalancedState); return; }
        current=stack.back(); stack.pop_back();
    }
    InkStatus finish(SkRect* output) {
        if (!stack.empty()) fail(InkStatus::UnbalancedState);
        if (status == InkStatus::Ok) *output = bounds;
        return status;
    }
private:
    void fail(InkStatus error) { if (status == InkStatus::Ok) status=error; }
    void text(const sk_sp<SkTextBlob>& blob,SkScalar x,SkScalar y,const SkPaint& paint) {
        if (!std::isfinite(x) || !std::isfinite(y)) { fail(InkStatus::NonFinite); return; }
        if (!blob) return;
        SkRect box=blob->bounds();
        if (!box.isFinite()) { fail(InkStatus::NonFinite); return; }
        if (box.isEmpty()) return;
        box.offset(x,y); shape(box,paint);
    }
    void shape(const SkRect& rect,const SkPaint& paint) {
        if (!rect.isFinite()) { fail(InkStatus::NonFinite); return; }
        // Device hairlines have no fixed conservative local bound at arbitrary
        // zoom. Select explicit capability/error behavior before activation.
        if (!paint.canComputeFastBounds() ||
            (paint.getStyle()!=SkPaint::kFill_Style && paint.getStrokeWidth()==0)) {
            fail(InkStatus::UnsupportedPaint); return;
        }
        SkRect storage;
        SkRect expanded=paint.computeFastBounds(rect,&storage);
        expanded.offset(current.x,current.y);
        if (!expanded.isFinite()) { fail(InkStatus::NonFinite); return; }
        if (!expanded.isEmpty()) bounds.join(expanded);
    }
    InkStatus status=InkStatus::Ok;
    SkRect bounds=SkRect::MakeEmpty();
    Translation current;
    std::vector<Translation> stack;
};
}

extern "C" uint8_t C_Paragraph_inkBounds(
    skia::textlayout::Paragraph* paragraph, SkRect* output) {
    if (!paragraph || !output) return static_cast<uint8_t>(InkStatus::InvalidInput);
    NativeInkCollector collector;
    paragraph->paint(&collector, 0, 0);
    return static_cast<uint8_t>(collector.finish(output));
}
