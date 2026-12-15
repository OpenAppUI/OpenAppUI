//! Shared native collection construction and platform family resolution.

use skia_safe::textlayout::{FontCollection, TypefaceFontProvider};

/// What the shaper shapes against: the Skia font collection (bundled faces
/// and aliases on its asset manager) plus the [`crate::FontCollection`]'s
/// codepoint-range fallback policy, which the Skia collection cannot carry.
/// Derefs to the Skia collection so measurement helpers keep their calls.
#[derive(Clone)]
pub(crate) struct ShaperFonts {
    pub(crate) skia: FontCollection,
    pub(crate) fallback: Option<std::rc::Rc<crate::font_collection::FallbackPolicy>>,
}

impl ShaperFonts {
    fn system() -> Self {
        Self {
            skia: system_collection(),
            fallback: None,
        }
    }
}

impl core::ops::Deref for ShaperFonts {
    type Target = FontCollection;
    fn deref(&self) -> &FontCollection {
        &self.skia
    }
}

impl core::ops::DerefMut for ShaperFonts {
    fn deref_mut(&mut self) -> &mut FontCollection {
        &mut self.skia
    }
}

impl From<&ShaperFonts> for FontCollection {
    fn from(fonts: &ShaperFonts) -> Self {
        fonts.skia.clone()
    }
}

impl From<ShaperFonts> for FontCollection {
    fn from(fonts: ShaperFonts) -> Self {
        fonts.skia
    }
}

/// The installed app-wide collection, else the system default without a
/// fallback policy.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn default_collection() -> ShaperFonts {
    crate::font_install::installed_collection().unwrap_or_else(ShaperFonts::system)
}

/// The system-default Skia collection: the host font manager, no app faces.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn system_collection() -> FontCollection {
    thread_local! {
        // Retained immutable backend service; app font installation is separately owned.
        static DEFAULT: FontCollection = make_collection(openapp_paint::__private::default_font_manager(), None);
    }
    DEFAULT.with(Clone::clone)
}

/// Derive what the shaper reads from `fc`: its bundled faces and aliases (see
/// [`build_skia_font_collection`]) and its fallback policy. `None` when `fc`
/// carries none of the three. A collection with a policy but no faces or
/// aliases shapes against `faces()` — the caller's base collection.
pub(crate) fn shaper_fonts(
    fc: &crate::FontCollection,
    faces: impl FnOnce() -> FontCollection,
) -> Option<ShaperFonts> {
    let fallback = fc.fallback_policy();
    match (build_skia_font_collection(fc), fallback) {
        (None, None) => None,
        (Some(skia), fallback) => Some(ShaperFonts { skia, fallback }),
        (None, fallback) => Some(ShaperFonts {
            skia: faces(),
            fallback,
        }),
    }
}

/// Add `text` to `builder` under the current `style`, applying `fonts`'
/// fallback policy: each
/// stretch of text under one fallback chain is added under a copy of `style`
/// whose family list is the style's own families followed by the chain's (see
/// the "How a fallback chain shapes text" section of the `font_collection`
/// module). Without a policy, or where the chain adds no family, the text is
/// added under `style` itself, unchanged.
pub(crate) fn add_text_with_fallback(
    builder: &mut skia_safe::textlayout::ParagraphBuilder,
    style: &skia_safe::textlayout::TextStyle,
    text: &str,
    fonts: &ShaperFonts,
) {
    let Some(policy) = fonts.fallback.as_deref().filter(|_| !text.is_empty()) else {
        builder.add_text(text);
        return;
    };
    let base: Vec<String> = style.font_families().iter().map(str::to_owned).collect();
    let tag = style.locale();
    let language = if tag.is_empty() {
        policy.active_language().to_owned()
    } else {
        tag.split(['-', '_']).next().unwrap_or_default().to_owned()
    };
    for (range, chain) in fallback_segments(text, policy) {
        let families = merged_families(&base, &policy.families(chain, &language), fonts);
        let piece = &text[range];
        if families.len() == base.len() {
            builder.add_text(piece);
            continue;
        }
        let mut run = style.clone();
        run.set_font_families(&families);
        builder.push_style(&run);
        builder.add_text(piece);
        builder.pop();
    }
}

/// `base` followed by the platform-resolved names of `chain` that `base` does
/// not already hold; `system-fallback` is the platform's own fallback, which
/// always follows, so it is not a family to look up.
fn merged_families(base: &[String], chain: &[String], fonts: &FontCollection) -> Vec<String> {
    let mut families = base.to_vec();
    for family in chain {
        if family == "system-fallback" {
            continue;
        }
        let family = resolve_platform_alias(family, fonts).into_owned();
        if !families.contains(&family) {
            families.push(family);
        }
    }
    families
}

/// Split `text` into maximal stretches under one chain (`None` = the
/// catch-all). A grapheme cluster is never split and takes the chain of its
/// first character; whitespace and control clusters join the stretch before
/// them (leading ones the stretch after them).
fn fallback_segments(
    text: &str,
    policy: &crate::font_collection::FallbackPolicy,
) -> Vec<(core::ops::Range<usize>, Option<usize>)> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut segments: Vec<(core::ops::Range<usize>, Option<usize>)> = Vec::new();
    let mut leading: Option<usize> = None;
    for (start, cluster) in text.grapheme_indices(true) {
        let end = start + cluster.len();
        let Some(first) = cluster.chars().next() else {
            continue;
        };
        if first.is_whitespace() || first.is_control() {
            match segments.last_mut() {
                Some(last) => last.0.end = end,
                None => {
                    leading.get_or_insert(start);
                }
            }
            continue;
        }
        let chain = policy.chain_for(u32::from(first));
        match segments.last_mut() {
            Some(last) if last.1 == chain => last.0.end = end,
            _ => segments.push((leading.take().unwrap_or(start)..end, chain)),
        }
    }
    if segments.is_empty()
        && let Some(first) = text.chars().next()
    {
        segments.push((0..text.len(), policy.chain_for(u32::from(first))));
    }
    segments
}

/// The most a collection's native paragraph cache may hold. The cache saves
/// reshaping a paragraph that is laid out again unchanged, at another width
/// or after its measuring pass; it keeps whole shaped paragraphs and bounds
/// itself only at 128 of them, so a few long paragraphs cost megabytes each.
/// Under this limit it drops the least recently used ones and declines a
/// paragraph larger than the limit on its own.
const PARAGRAPH_CACHE_BYTES: usize = 2 * 1024 * 1024;

fn make_collection(
    manager: skia_safe::FontMgr,
    assets: Option<TypefaceFontProvider>,
) -> FontCollection {
    // App assets need an explicit system-default family so an unknown family
    // cannot accidentally choose the first bundled face. The bare default
    // preserves its historical unnamed fallback.
    let default_family = assets.as_ref().and_then(|_| {
        manager
            .legacy_make_typeface(None, skia_safe::FontStyle::default())
            .map(|face| face.family_name())
    });
    let mut collection = FontCollection::new();
    collection.set_default_font_manager(manager, default_family.as_deref());
    if let Some(assets) = assets {
        collection.set_asset_font_manager(skia_safe::FontMgr::from(assets));
    }
    collection
        .paragraph_cache_mut()
        .set_total_byte_limit(PARAGRAPH_CACHE_BYTES);
    collection
}

/// Derive a Skia textlayout `FontCollection` from a [`crate::FontCollection`]
/// wiring both app-bundled faces ([`crate::FontCollection::register_font`])
/// and family aliases ([`crate::FontCollection::set_family_alias`]) onto a
/// Skia `TypefaceFontProvider` installed as the derived collection's ASSET font
/// manager.
///
/// Returns `None` when the collection carries **nothing the shaper would
/// consult** — no bundled faces and no resolvable aliases — so the caller can
/// fall back to the cheap shared system-default collection (byte-identical to
/// `TextLayoutEngine::new()`'s default path). Returns `Some` only when at least
/// one asset face was registered.
///
/// Alias resolution (for each `from -> to`):
/// * `from` is itself bundled → skip (a real face always wins over its alias);
/// * else resolve `to` from the bundled faces, then from the platform
///   `FontMgr` — and register that face UNDER the `from` name, so
///   `set_font_families(&[from])` in `build_skia_paragraph` resolves to `to`;
/// * else the alias is unresolvable → dropped (the requested family falls
///   through to the platform default at shape time — never a panic).
///
/// `pub(crate)` per foreign-type discipline: the `skia_safe::textlayout::FontCollection`
/// return type never leaks past the crate boundary (the public seam is
/// [`crate::TextLayoutEngine::with_font_collection`] / [`crate::install_font_collection`],
/// both of which take/return only crate + primitive types).
pub(crate) fn build_skia_font_collection(
    fc: &crate::FontCollection,
) -> Option<skia_safe::textlayout::FontCollection> {
    use skia_safe::textlayout::TypefaceFontProvider;

    // Fast out: a collection with neither bundled faces nor aliases derives to
    // the plain system default — let the caller take the shared thread-local.
    if fc.bundled.is_empty() && fc.aliases.is_empty() {
        return None;
    }

    let default_mgr = openapp_paint::__private::default_font_manager();
    let mut provider = TypefaceFontProvider::new();
    let mut registered = false;

    // Bundled faces under their own family names (every style of a family;
    // the provider matches the requested weight / slant against them).
    for (family, faces) in &fc.bundled {
        for typeface in faces {
            provider.register_typeface(typeface.clone(), Some(family.as_str()));
            registered = true;
        }
    }

    // G117 aliases: register the resolved `to` face under the `from` name,
    // UNLESS `from` is itself a bundled face (a real face wins over its alias).
    for (from, to) in &fc.aliases {
        if fc.bundled.contains_key(from) {
            continue;
        }
        let faces = fc.bundled.get(to).cloned().unwrap_or_else(|| {
            default_mgr
                .match_family_style(to, skia_safe::FontStyle::default())
                .into_iter()
                .collect()
        });
        for face in faces {
            provider.register_typeface(face, Some(from.as_str()));
            registered = true;
        }
        // Unresolvable alias: dropped — the requested family falls to the
        // platform default at shape time (documented on `set_family_alias`).
    }

    if !registered {
        // Only unresolvable aliases and no bundled faces: nothing to install.
        return None;
    }

    // Build a FRESH Skia collection — never mutate the process-wide
    // thread-local default via a refcounted clone, which would poison every
    // `Self::new()` engine on the thread. The immutable manager service is
    // shared; only the app's asset provider and collection are fresh.
    //
    // CRITICAL — pin the DEFAULT FAMILY NAME on the default manager. Without
    // it, Skia's `FontCollection` resolves an EMPTY or unknown `font_family`
    // (the vast majority of app text — every widget that never sets a family)
    // to a face from the ASSET manager (the first bundled typeface), so
    // installing bundled fonts would silently repaint all default-font text in
    // a bundled face. Naming the system default family (the host's
    // `legacy_make_typeface(None)` family) routes empty / unknown families to
    // the SYSTEM DEFAULT instead — bundled faces resolve ONLY when explicitly
    // named, and an unresolvable alias falls to the platform default (the
    // `set_family_alias` contract). Verified by the G117 witnesses.
    Some(make_collection(default_mgr, Some(provider)))
}

/// Map a portable / foreign family name to this platform's concrete family:
/// `system-ui` → SF Pro Text / Segoe UI,
/// `monospace` / `monospace-ui` → Menlo / Consolas, `Menlo` → Consolas on Windows, and so
/// on — the alias table of `FontCollection::platform_default`, with installed
/// Noto/DejaVu alternatives probed for Linux (PR #154). Applied at
/// the STYLE level, right before Skia sees the family, so the concrete
/// family's whole style set (bold, italic) is what shapes; the Skia
/// collection itself is untouched. Names without an alias pass through.
///
/// The rule is the one an app alias follows (`FontCollection::set_family_alias`):
/// a family PRESENT in `fonts` (bundled, aliased by the app, or a host family)
/// always shapes in its own face; the platform alias applies only to an absent
/// family. The presence answer comes from `fonts`' own typeface lookup, which
/// the collection caches per family.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn resolve_platform_alias<'a>(
    family: &'a str,
    fonts: &FontCollection,
) -> std::borrow::Cow<'a, str> {
    thread_local! {
        static PLATFORM_ALIASES: std::collections::HashMap<String, String> =
            crate::font_collection::platform_family_aliases(openapp_geo::Platform::current());
    }
    PLATFORM_ALIASES.with(|aliases| match aliases.get(family) {
        Some(to) if !family_present(fonts, family) => std::borrow::Cow::Owned(to.clone()),
        _ => std::borrow::Cow::Borrowed(family),
    })
}

/// Whether `fonts` holds a face for `family` itself. Skia's lookup answers an
/// absent family with the collection's default face, so a face counts as
/// `family`'s when it carries that family name or differs from the face an
/// absent name resolves to (a bundled face or an app alias registered under
/// `family` carries its own family name).
fn family_present(fonts: &FontCollection, family: &str) -> bool {
    /// A family name no font carries.
    const ABSENT: &str = "openapp-absent-family-0b7e";
    let style = skia_safe::FontStyle::default();
    let mut fonts = fonts.clone();
    let Some(face) = fonts.find_typefaces(&[family], style).into_iter().next() else {
        return false;
    };
    if face.family_name().eq_ignore_ascii_case(family) {
        return true;
    }
    fonts
        .find_typefaces(&[ABSENT], style)
        .first()
        .is_none_or(|absent| absent.unique_id() != face.unique_id())
}

#[cfg(test)]
mod paragraph_cache_limit_tests {
    use super::*;
    use skia_safe::textlayout::{ParagraphBuilder, ParagraphStyle};

    fn collection() -> FontCollection {
        make_collection(openapp_paint::__private::default_font_manager(), None)
    }

    /// Text `words` words long that shares neither its start nor its end with
    /// another index's text, so the cache does not take it for an edit of the
    /// paragraph it cached last.
    fn text(index: usize, words: usize) -> String {
        format!("{index:04} ").repeat(words)
    }

    fn shape(fonts: &FontCollection, text: &str) {
        let mut builder = ParagraphBuilder::new(&ParagraphStyle::new(), fonts);
        builder.add_text(text);
        builder.build().layout(300.0);
    }

    #[test]
    fn collections_bound_their_paragraph_cache() {
        openapp_test_worker::on_main(|| {
            assert_eq!(
                collection().paragraph_cache().total_byte_limit(),
                PARAGRAPH_CACHE_BYTES
            );
            assert_eq!(
                system_collection().paragraph_cache().total_byte_limit(),
                PARAGRAPH_CACHE_BYTES
            );
        });
    }

    #[test]
    fn byte_limit_drops_the_least_recently_used_paragraphs() {
        openapp_test_worker::on_main(|| {
            const LIMIT: usize = 64 * 1024;
            let mut fonts = collection();
            assert_eq!(
                fonts.paragraph_cache_mut().set_total_byte_limit(LIMIT),
                PARAGRAPH_CACHE_BYTES
            );
            for index in 0..40 {
                shape(&fonts, &text(index, 100 + index));
                assert!(fonts.paragraph_cache().total_bytes_used() <= LIMIT);
            }
            let kept = fonts.paragraph_cache_mut().count();
            assert!(kept > 0 && kept < 40, "kept {kept} of 40");

            // The newest paragraph is still cached: shaping it again adds nothing.
            let used = fonts.paragraph_cache().total_bytes_used();
            shape(&fonts, &text(39, 139));
            assert_eq!(fonts.paragraph_cache_mut().count(), kept);
            assert_eq!(fonts.paragraph_cache().total_bytes_used(), used);
        });
    }

    #[test]
    fn a_paragraph_over_the_limit_is_not_cached() {
        openapp_test_worker::on_main(|| {
            let mut fonts = collection();
            fonts.paragraph_cache_mut().set_total_byte_limit(64 * 1024);
            shape(&fonts, &text(1, 20));
            let (kept, used) = (
                fonts.paragraph_cache_mut().count(),
                fonts.paragraph_cache().total_bytes_used(),
            );
            assert_eq!(kept, 1);
            shape(&fonts, &text(2, 2000));
            assert_eq!(fonts.paragraph_cache_mut().count(), kept);
            assert_eq!(fonts.paragraph_cache().total_bytes_used(), used);
        });
    }

    #[test]
    fn without_a_limit_only_the_count_bounds_the_cache() {
        openapp_test_worker::on_main(|| {
            let mut fonts = collection();
            fonts.paragraph_cache_mut().set_total_byte_limit(0);
            for index in 0..3 {
                shape(&fonts, &text(index, 2000));
            }
            assert_eq!(fonts.paragraph_cache_mut().count(), 3);
            let used = fonts.paragraph_cache().total_bytes_used();
            assert!(used > 3 * 2000 * 5, "used {used}");

            // Lowering the limit drops what no longer fits; reset clears the total.
            assert_eq!(
                fonts.paragraph_cache_mut().set_total_byte_limit(used / 2),
                0
            );
            assert!(fonts.paragraph_cache().total_bytes_used() <= used / 2);
            assert!(fonts.paragraph_cache_mut().count() < 3);
            fonts.paragraph_cache_mut().reset();
            assert_eq!(fonts.paragraph_cache().total_bytes_used(), 0);
            assert_eq!(fonts.paragraph_cache_mut().count(), 0);
        });
    }

    /// A typeface may remember the glyph of each character (the vendored
    /// CoreText one does). A remembered glyph is the one the font gives:
    /// three typefaces over the same font data are asked in different orders,
    /// and agree.
    #[test]
    fn remembered_glyphs_are_the_fonts_own() {
        let mgr = skia_safe::FontMgr::new();
        let system = mgr
            .legacy_make_typeface(None, skia_safe::FontStyle::default())
            .expect("the host's default typeface");
        // `to_font_bytes` builds the data from the font's tables. A system
        // font has no existing stream to hand out on macOS, so
        // `to_existing_font_data` answers `None` there.
        let (bytes, index) = system.to_font_bytes().expect("font data");
        let data = skia_safe::Data::new_copy(&bytes);
        let fresh = || mgr.new_from_data(data.clone(), index).expect("typeface");
        let chars: Vec<skia_safe::Unichar> =
            "The quick brown fox, AV fi \u{e4}\u{f6}\u{fc}\u{df} \u{3a9} \u{416} \u{65e5}\u{672c} \u{1f600} \u{10ffff}\u{0}\t\n"
                .chars()
                .map(|c| c as skia_safe::Unichar)
                .collect();
        let batch = |face: &skia_safe::Typeface, chars: &[skia_safe::Unichar]| {
            let mut glyphs = vec![0; chars.len()];
            face.unichars_to_glyphs(chars, &mut glyphs);
            glyphs
        };
        // Asked once as a whole, nothing remembered yet: the font's answer.
        let first = fresh();
        let own = batch(&first, &chars);
        assert!(own.iter().filter(|g| **g != 0).count() > 20, "{own:?}");
        assert_eq!(batch(&first, &chars), own, "the same question again");

        // A character at a time, each asked twice.
        let second = fresh();
        assert_ne!(first.unique_id(), second.unique_id());
        for (c, glyph) in chars.iter().zip(&own) {
            assert_eq!(second.unichar_to_glyph(*c), *glyph, "U+{c:X} first");
            assert_eq!(second.unichar_to_glyph(*c), *glyph, "U+{c:X} again");
        }
        assert_eq!(batch(&second, &chars), own);

        // A long request, partly remembered, then wholly.
        let third = fresh();
        let _ = third.unichar_to_glyph('T' as skia_safe::Unichar);
        let long: Vec<_> = chars
            .iter()
            .copied()
            .cycle()
            .take(chars.len() * 40)
            .collect();
        let expected: Vec<_> = own.iter().copied().cycle().take(long.len()).collect();
        assert_eq!(batch(&third, &long), expected);
        assert_eq!(batch(&third, &long), expected);
    }
}
