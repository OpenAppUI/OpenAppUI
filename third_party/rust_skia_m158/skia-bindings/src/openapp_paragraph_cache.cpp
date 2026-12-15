// OpenApp: the paragraph cache byte limit (Skia patch 0012).
#include "modules/skparagraph/include/ParagraphCache.h"
extern "C" size_t C_ParagraphCache_setTotalByteLimit(
        skia::textlayout::ParagraphCache* cache, size_t limit) {
    return cache->setTotalByteLimit(limit);
}

extern "C" size_t C_ParagraphCache_getTotalByteLimit(
        const skia::textlayout::ParagraphCache* cache) {
    return cache->getTotalByteLimit();
}

extern "C" size_t C_ParagraphCache_getTotalBytesUsed(
        const skia::textlayout::ParagraphCache* cache) {
    return cache->getTotalBytesUsed();
}
