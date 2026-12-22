//! Prepared query shared by text search participants.
use openapp_text::FindOptions;

/// Find candidates in original UTF-8 byte coordinates, then apply the same
/// UAX-29 whole-word filter to literal and regular-expression searches.
/// Unicode simple case folding is supplied by the same engine in both modes.
/// Invalid patterns and empty/zero-width matches produce no results.
pub(crate) fn find_in(
    haystack: &str,
    query: &str,
    opts: FindOptions,
) -> Vec<core::ops::Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let Some(re) = prepared_query(query, opts) else {
        return Vec::new();
    };
    // Empty matches cannot be replaced safely by FindBar's range replacement.
    let candidates = re
        .find_iter(haystack)
        .map(|m| m.range())
        .filter(|r| !r.is_empty());
    if !opts.whole_word {
        return candidates.collect();
    }
    use unicode_segmentation::UnicodeSegmentation;
    let bounds: std::collections::HashSet<usize> = haystack
        .split_word_bound_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(haystack.len()))
        .collect();
    candidates
        .filter(|r| bounds.contains(&r.start) && bounds.contains(&r.end))
        .collect()
}

// One bounded per-thread cache shares the prepared query across page participants.
// The Rc is taken out before searching, allowing nested searches safely.
struct PreparedQuery {
    query: String,
    regex: bool,
    case_sensitive: bool,
    compiled: Result<std::rc::Rc<regex::Regex>, openapp_platform::FindQueryStatus>,
}
thread_local! {
    static PREPARED_QUERY: std::cell::RefCell<Option<PreparedQuery>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn prepared_query(query: &str, opts: FindOptions) -> Option<std::rc::Rc<regex::Regex>> {
    prepared_result(query, opts).ok()
}
pub(crate) fn query_status(query: &str, opts: FindOptions) -> openapp_platform::FindQueryStatus {
    if query.is_empty() {
        return openapp_platform::FindQueryStatus::Empty;
    }
    match prepared_result(query, opts) {
        Ok(_) => openapp_platform::FindQueryStatus::Ready,
        Err(error) => error,
    }
}
#[cfg_attr(debug_assertions, inline(never))]
fn prepared_result(
    query: &str,
    opts: FindOptions,
) -> Result<std::rc::Rc<regex::Regex>, openapp_platform::FindQueryStatus> {
    PREPARED_QUERY.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(prepared) = cache.as_ref() {
            if prepared.query == query
                && prepared.regex == opts.regex
                && prepared.case_sensitive == opts.case_sensitive
            {
                return prepared.compiled.clone();
            }
        }
        let pattern = if opts.regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        let compiled = regex::RegexBuilder::new(&pattern)
            .case_insensitive(!opts.case_sensitive)
            // `^` and `$` match at every line, as in other find bars.
            .multi_line(true)
            .crlf(true)
            .build()
            .map(std::rc::Rc::new)
            .map_err(|error| query_error(&pattern, error));
        *cache = Some(PreparedQuery {
            query: query.to_owned(),
            regex: opts.regex,
            case_sensitive: opts.case_sensitive,
            compiled: compiled.clone(),
        });
        compiled
    })
}

fn query_error(pattern: &str, error: regex::Error) -> openapp_platform::FindQueryStatus {
    use openapp_platform::FindQueryStatus as Status;
    if let regex::Error::CompiledTooBig(limit) = error {
        return Status::Limited { limit };
    }
    let mut span = None;
    let mut incomplete = false;
    // Reuse the SAME engine grammar only after a compiler syntax error, once
    // per prepared-cache miss. Matching still has exactly one compiled engine.
    if let Err(error) = regex_syntax::Parser::new().parse(pattern) {
        match error {
            regex_syntax::Error::Parse(error) => {
                use regex_syntax::ast::ErrorKind::*;
                incomplete = matches!(
                    error.kind(),
                    ClassUnclosed
                        | EscapeUnexpectedEof
                        | FlagUnexpectedEof
                        | GroupNameUnexpectedEof
                        | GroupUnclosed
                        | RepetitionCountUnclosed
                        | SpecialWordBoundaryUnclosed
                        | SpecialWordOrRepetitionUnexpectedEof
                );
                span = Some(error.span().start.offset..error.span().end.offset);
            }
            regex_syntax::Error::Translate(error) => {
                span = Some(error.span().start.offset..error.span().end.offset)
            }
            _ => {}
        }
    }
    let message = error.to_string();
    if incomplete {
        Status::Incomplete { message, span }
    } else {
        Status::Invalid { message, span }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn participants_reuse_the_compiled_query_and_options_replace_the_bounded_cache() {
        let options = FindOptions::default();
        let first = prepared_query("über", options).unwrap();
        for _ in 0..1000 {
            assert!(std::rc::Rc::ptr_eq(
                &first,
                &prepared_query("über", options).unwrap()
            ));
        }
        let exact = prepared_query("über", options.with_case_sensitive(true)).unwrap();
        assert!(!std::rc::Rc::ptr_eq(&first, &exact));
        assert!(!exact.is_match("Über"));
        assert!(first.is_match("Über"));
        assert!(prepared_query("a(", options.with_regex(true)).is_none());
        assert!(prepared_query("a(", options).unwrap().is_match("a("));
    }
    #[test]
    fn g267_cached_native_validation_distinguishes_draft_error_valid_and_zero_width() {
        use openapp_platform::FindQueryStatus as Status;
        let opts = FindOptions::default().with_regex(true);
        assert!(matches!(
            query_status("a(", opts),
            Status::Incomplete { .. }
        ));
        assert!(matches!(
            query_status("[z-a]", opts),
            Status::Invalid { .. }
        ));
        assert!(matches!(
            query_status("(?=a)", opts),
            Status::Invalid { .. }
        ));
        assert_eq!(query_status("not-present", opts), Status::Ready);
        assert_eq!(query_status("a(", opts.with_regex(false)), Status::Ready);
        assert_eq!(query_status("", opts), Status::Empty);
        assert_eq!(query_status("\\b", opts), Status::Ready);
        assert!(find_in("text", "\\b", opts).is_empty());
        assert!(matches!(
            query_status("a{100000000}", opts),
            Status::Limited { .. }
        ));
        let one = prepared_query("über", opts).unwrap();
        let _ = query_status("über", opts);
        let two = prepared_query("über", opts).unwrap();
        assert!(std::rc::Rc::ptr_eq(&one, &two));
    }
}
