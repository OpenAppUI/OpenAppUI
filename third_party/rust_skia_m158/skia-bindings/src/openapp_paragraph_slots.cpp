// Source-ordered optional slots from the pinned ParagraphImpl factory.
#include "modules/skparagraph/src/ParagraphImpl.h"
#include "modules/skparagraph/src/TextLine.h"
#include <algorithm>
#include <cstdint>
#include <limits>
#include <unordered_map>
#include <vector>

extern "C" size_t C_Paragraph_placeholderSlotCount(skia::textlayout::Paragraph* paragraph) {
    if (!paragraph) return std::numeric_limits<size_t>::max();
    auto* owner=static_cast<skia::textlayout::ParagraphImpl*>(paragraph);
    size_t count=0;
    for (const auto& slot:owner->placeholders()) {
        // Build appends one fake zero-byte terminal entry, not a source slot.
        if (slot.fRange.width()!=0) ++count;
    }
    return count;
}
// Output positions are ORIGINAL NATIVE EMISSION ordinals, each carrying its
// actual native UTF8 byte. A clipped/unlaid-out slot remains present=0 in place.
// No private C++ layout, native TextBox vector or callback crosses this FFI.
extern "C" uint8_t C_Paragraph_placeholderSlots(skia::textlayout::Paragraph* paragraph,
    size_t count,size_t* bytes,SkScalar* ltrb,size_t* rows,uint8_t* present) {
    using namespace skia::textlayout;
    if (!paragraph || (count && (!bytes || !ltrb || !rows || !present))) return 1;
    if (count>std::numeric_limits<size_t>::max()/4) return 1;
    auto* owner=static_cast<ParagraphImpl*>(paragraph);
    if (C_Paragraph_placeholderSlotCount(paragraph)!=count) return 2;
    std::unordered_map<size_t,size_t> original;
    size_t ordinal=0;
    for (const auto& slot:owner->placeholders()) {
        if (slot.fRange.width()==0) continue;
        if (!original.emplace(slot.fRange.start,ordinal).second) return 3;
        bytes[ordinal]=slot.fRange.start;rows[ordinal]=0;present[ordinal]=0;
        for(size_t c=0;c<4;++c) ltrb[4*ordinal+c]=0;
        ++ordinal;
    }
    size_t row=0;
    for (auto& line:owner->lines()) {
        // Keep the ACTUAL native rectangle implementation, including its
        // rounding/height/RTL policy; never pair its visual index with a source ID.
        std::vector<TextBox> boxes;
        line.getRectsForPlaceholders(boxes);
        std::vector<size_t> visual_bytes;
        line.iterateThroughVisualRuns(true,
            [&line,&visual_bytes](const Run* run,SkScalar runOffset,skia::textlayout::TextRange textRange,SkScalar* width) {
                const auto context=line.measureTextInsideOneRun(textRange,run,runOffset,0,true,
                    TextLine::TextAdjustment::GraphemeGluster);
                *width=context.clip.width();
                if (textRange.width()!=0 && run->isPlaceholder())
                    visual_bytes.push_back(run->textRange().start);
                return true;
            });
        // Current upstream returns these boxes in source order after measuring
        // visual runs. Join by actual source byte, preserving clipped holes.
        std::sort(visual_bytes.begin(), visual_bytes.end());
        if (boxes.size()!=visual_bytes.size()) return 3;
        for(size_t visual=0;visual<boxes.size();++visual) {
            const auto found=original.find(visual_bytes[visual]);
            if(found==original.end()) return 3;
            const size_t target=found->second;
            if(present[target]) return 4;
            const auto& rect=boxes[visual].rect;
            if(!rect.isFinite()) return 5;
            ltrb[4*target]=rect.fLeft;ltrb[4*target+1]=rect.fTop;
            ltrb[4*target+2]=rect.fRight;ltrb[4*target+3]=rect.fBottom;
            rows[target]=row;present[target]=1;
        }
        ++row;
    }
    return 0;
}
