//! One fail-closed source walk, workspace resolver and Rust lexical view.
use std::{
    fs, io,
    ops::Range,
    path::{Path, PathBuf},
};

/// Resolve an actual workspace table rather than a pathname or prose marker.
pub fn workspace_root(start: &Path) -> io::Result<PathBuf> {
    let start = start.canonicalize()?;
    for directory in start.ancestors() {
        let manifest = directory.join("Cargo.toml");
        match fs::metadata(&manifest) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Cargo.toml is not a file",
                ))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        }
        let text = fs::read_to_string(&manifest)?;
        let value: toml::Table = text.parse().map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {error}", manifest.display()),
            )
        })?;
        if value.get("workspace").is_some_and(toml::Value::is_table) {
            return Ok(directory.to_path_buf());
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("no Cargo workspace above {}", start.display()),
    ))
}

/// Resolve the caller's workspace with one shared rule.
pub fn resolve_workspace_root() -> PathBuf {
    let start = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().expect("current working directory"));
    workspace_root(&start).expect("audits require a readable Cargo workspace")
}

/// Collect files with the requested extensions, preserving read/stat errors.
/// Hidden directories and build outputs are outside source scope. Symlinks
/// never silently hide or import a subtree into an audit.
pub fn collect_files(
    directory: &Path,
    extensions: &[&str],
    out: &mut Vec<PathBuf>,
) -> io::Result<()> {
    let metadata = fs::symlink_metadata(directory)?;
    if metadata.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("source symlink: {}", directory.display()),
        ));
    }
    if metadata.is_file() {
        if directory
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| extensions.contains(&x))
        {
            out.push(directory.to_path_buf());
        }
        return Ok(());
    }
    let mut entries = fs::read_dir(directory)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name == "target" || name.starts_with("target-") {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("source symlink: {}", path.display()),
            ));
        }
        if kind.is_dir() {
            collect_files(&path, extensions, out)?;
        } else if path
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| extensions.contains(&x))
        {
            out.push(path);
        }
    }
    Ok(())
}

/// The common Rust source projection of the source walker.
pub fn collect_rs_files(directory: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    collect_files(directory, &["rs"], out)
}

/// A byte-aligned lexical view: original text, comments blanked, and code only.
/// It reuses the comment lexer's string/char/lifetime rules from the style
/// census, extending that single state machine to expose literal ranges.
pub struct Lexed {
    original: String,
    comments_blank: String,
    code: String,
    /// In source order, as are the comments.
    literals: Vec<Range<usize>>,
    /// Each comment's byte range and the 1-based line it opens on.
    comments: Vec<(Range<usize>, usize)>,
}
impl Lexed {
    /// Original UTF-8 source, including its prose.
    pub fn original(&self) -> &str {
        &self.original
    }
    /// Source with comments blanked and literals preserved.
    pub fn without_comments(&self) -> &str {
        &self.comments_blank
    }
    /// Source with comments and literals blanked at their original byte offsets.
    pub fn code(&self) -> &str {
        &self.code
    }
    /// Whether a byte position belongs to an actual comment.
    pub fn comment_at(&self, byte: usize) -> bool {
        self.comment_around(byte).is_some()
    }
    /// The range of the comment that holds a byte position.
    fn comment_around(&self, byte: usize) -> Option<&Range<usize>> {
        let after = self
            .comments
            .partition_point(|(range, _)| range.end <= byte);
        self.comments
            .get(after)
            .map(|(range, _)| range)
            .filter(|range| range.contains(&byte))
    }
    /// Whether this position belongs to an actual line comment, not a block
    /// comment or a literal containing an annotation-looking string.
    pub fn line_comment_at(&self, byte: usize) -> bool {
        self.comment_around(byte)
            .is_some_and(|range| self.original[range.start..].starts_with("//"))
    }
    /// The line-start literal flags used by taxonomy's fixture-scope API.
    pub fn line_starts_in_literal(&self) -> Vec<bool> {
        let mut at = 0;
        self.original
            .split_inclusive('\n')
            .map(|line| {
                let after = self.literals.partition_point(|range| range.end <= at);
                let inside = self
                    .literals
                    .get(after)
                    .is_some_and(|range| range.start < at);
                at += line.len();
                inside
            })
            .collect()
    }
    /// Every actual comment in source order, typed the way rustdoc reads it.
    /// Comment READERS (doc blocks, tombstones, directive markers) take this
    /// view instead of scanning lines for an opener, which a literal or a
    /// block comment fools.
    pub fn comments(&self) -> impl Iterator<Item = Comment<'_>> + '_ {
        (0..self.comments.len()).map(|index| self.comment(index))
    }
    /// The comment at `index` in source order.
    fn comment(&self, index: usize) -> Comment<'_> {
        let (range, line) = &self.comments[index];
        let raw = &self.original[range.clone()];
        let block = raw.starts_with("/*");
        let (kind, text) = if let Some(body) = raw.strip_prefix("//") {
            match body.as_bytes().first() {
                Some(b'/') if !body.starts_with("//") => (CommentKind::OuterDoc, &body[1..]),
                Some(b'!') => (CommentKind::InnerDoc, &body[1..]),
                _ => (CommentKind::Plain, body),
            }
        } else {
            let body = &raw[2..raw.len() - 2];
            match body.as_bytes().first() {
                Some(b'*') if !body.starts_with("**") && body.len() > 1 => {
                    (CommentKind::OuterDoc, &body[1..])
                }
                Some(b'!') => (CommentKind::InnerDoc, &body[1..]),
                _ => (CommentKind::Plain, body),
            }
        };
        Comment {
            kind,
            block,
            line: *line,
            range: range.clone(),
            text,
        }
    }
    /// The original with every comment's delimiters dropped and its prose kept
    /// (each comment reads as ` prose`), so a probe for a claim can span code,
    /// doc lines and plain notes alike.
    pub fn without_delimiters(&self) -> String {
        let mut text = String::with_capacity(self.original.len());
        let mut at = 0;
        for comment in self.comments() {
            text.push_str(&self.original[at..comment.range.start]);
            text.push(' ');
            text.push_str(comment.text);
            at = comment.range.end;
        }
        text.push_str(&self.original[at..]);
        text
    }
    /// The original with every inner doc comment (`//!`, `/*! */`) demoted to a
    /// plain one (its `!` blanked; prose and byte offsets kept) — for inlining
    /// a module file into its parent, where an inner doc would not parse.
    pub fn inner_docs_as_plain(&self) -> String {
        let mut bytes = self.original.clone().into_bytes();
        for comment in self
            .comments()
            .filter(|comment| comment.kind == CommentKind::InnerDoc)
        {
            bytes[comment.range.start + 2] = b' ';
        }
        String::from_utf8(bytes).expect("an ASCII byte replaced by an ASCII byte")
    }
    /// The outer doc comments the item starting at `byte` carries, in source
    /// order: rustdoc's rule — walking up, attributes, whitespace and plain
    /// comments are passed over; any other code ends the block.
    pub fn doc_before(&self, byte: usize) -> Vec<Comment<'_>> {
        let mut block = Vec::new();
        let mut cursor = byte;
        let above = self
            .comments
            .partition_point(|(range, _)| range.end <= byte);
        for comment in (0..above).rev().map(|index| self.comment(index)) {
            if !only_attributes(&self.code[comment.range.end..cursor]) {
                break;
            }
            match comment.kind {
                CommentKind::OuterDoc => block.push(comment.clone()),
                CommentKind::Plain => {}
                CommentKind::InnerDoc => break,
            }
            cursor = comment.range.start;
        }
        block.reverse();
        block
    }
    /// Decode actual string literals through Syn; chars never become path pins.
    pub fn string_values(&self) -> Vec<String> {
        self.literals
            .iter()
            .filter_map(|range| {
                match syn::parse_str::<syn::Lit>(&self.original[range.clone()]).ok()? {
                    syn::Lit::Str(value) => Some(value.value()),
                    syn::Lit::ByteStr(value) => String::from_utf8(value.value()).ok(),
                    _ => None,
                }
            })
            .collect()
    }
}
/// What a comment is to rustdoc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentKind {
    /// `// …` and `/* … */` (also `//// …` and `/*** … */`, which rustdoc ignores).
    Plain,
    /// `/// …` and `/** … */`: documents the item that follows.
    OuterDoc,
    /// `//! …` and `/*! … */`: documents the enclosing item.
    InnerDoc,
}
/// One actual comment: its kind, whether it is a block (`/* … */`) or a line
/// comment, the 1-based line it opens on, its byte range in the original, and
/// its prose (the text inside its delimiters).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment<'a> {
    /// What the comment is to rustdoc.
    pub kind: CommentKind,
    /// `/* … */` rather than `// …`.
    pub block: bool,
    /// The 1-based line the comment opens on.
    pub line: usize,
    /// Its byte range in the original, delimiters included.
    pub range: Range<usize>,
    /// Its prose: the text inside its delimiters.
    pub text: &'a str,
}
/// Whether a code-view gap (comments and literals already blanked) holds only
/// whitespace and outer attributes.
fn only_attributes(gap: &str) -> bool {
    let bytes = gap.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at].is_ascii_whitespace() {
            at += 1;
            continue;
        }
        if !bytes[at..].starts_with(b"#[") {
            return false;
        }
        at += 1;
        let mut depth = 0;
        loop {
            match bytes.get(at) {
                None => return false,
                Some(b'[') => depth += 1,
                Some(b']') => {
                    depth -= 1;
                    if depth == 0 {
                        at += 1;
                        break;
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }
    true
}
fn blank(bytes: &mut [u8], range: Range<usize>) {
    for byte in &mut bytes[range] {
        if !matches!(*byte, b'\r' | b'\n') {
            *byte = b' ';
        }
    }
}
fn quoted_end(bytes: &[u8], quote: usize, delimiter: u8) -> Result<usize, String> {
    let mut at = quote + 1;
    while at < bytes.len() {
        if bytes[at] == b'\\' {
            at = (at + 2).min(bytes.len());
        } else if bytes[at] == delimiter {
            return Ok(at + 1);
        } else {
            at += 1;
        }
    }
    Err(format!("unterminated literal at byte {quote}"))
}

/// Lex Rust once, preserving byte offsets/newlines and rejecting truncated spans.
/// Nested comments, byte/C/raw strings, escaped chars, Unicode and lifetimes
/// share this state machine instead of audit-specific approximations.
pub fn lex(source: &str) -> Result<Lexed, String> {
    let bytes = source.as_bytes();
    let mut comments_blank = bytes.to_vec();
    let mut code = bytes.to_vec();
    let mut literals = Vec::new();
    let mut comments: Vec<(Range<usize>, usize)> = Vec::new();
    // The line of each comment, counted on from the comment before it.
    let line_at = |comments: &[(Range<usize>, usize)], start: usize| {
        let (from, line) = comments
            .last()
            .map_or((0, 1), |(range, line)| (range.start, *line));
        line + bytes[from..start]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
    };
    let mut at = 0;
    while at < bytes.len() {
        let start = at;
        // Nothing below starts with any other byte, and most of a file is other bytes.
        if !matches!(bytes[at], b'/' | b'b' | b'c' | b'r' | b'"' | b'\'') {
            at += 1;
            continue;
        }
        if bytes[at..].starts_with(b"//") {
            at += 2;
            while at < bytes.len() && bytes[at] != b'\n' {
                at += 1;
            }
            let range = start..at;
            blank(&mut comments_blank, range.clone());
            blank(&mut code, range.clone());
            let line = line_at(&comments, start);
            comments.push((range, line));
            continue;
        }
        if bytes[at..].starts_with(b"/*") {
            at += 2;
            let mut depth = 1;
            while at < bytes.len() && depth > 0 {
                if bytes[at..].starts_with(b"/*") {
                    depth += 1;
                    at += 2;
                } else if bytes[at..].starts_with(b"*/") {
                    depth -= 1;
                    at += 2;
                } else {
                    at += 1;
                }
            }
            if depth != 0 {
                return Err(format!("unterminated comment at byte {start}"));
            }
            let range = start..at;
            blank(&mut comments_blank, range.clone());
            blank(&mut code, range.clone());
            let line = line_at(&comments, start);
            comments.push((range, line));
            continue;
        }
        let mut prefix = at;
        if matches!(bytes[at], b'b' | b'c')
            && matches!(bytes.get(at + 1), Some(b'r' | b'"' | b'\''))
        {
            prefix += 1;
        }
        if bytes[prefix] == b'r' {
            let mut quote = prefix + 1;
            while quote < bytes.len() && bytes[quote] == b'#' {
                quote += 1;
            }
            if bytes.get(quote) == Some(&b'"') {
                let hashes = quote - prefix - 1;
                at = quote + 1;
                let mut closed = false;
                while at < bytes.len() {
                    if bytes[at] == b'"'
                        && bytes
                            .get(at + 1..at + 1 + hashes)
                            .is_some_and(|tail| tail.iter().all(|byte| *byte == b'#'))
                    {
                        at += 1 + hashes;
                        closed = true;
                        break;
                    }
                    at += 1;
                }
                if !closed {
                    return Err(format!("unterminated raw literal at byte {start}"));
                }
                let range = start..at;
                blank(&mut code, range.clone());
                literals.push(range);
                continue;
            }
        }
        if bytes[prefix] == b'"' {
            at = quoted_end(bytes, prefix, b'"')?;
            let range = start..at;
            blank(&mut code, range.clone());
            literals.push(range);
            continue;
        }
        if bytes[prefix] == b'\'' && prefix + 1 == bytes.len() {
            return Err(format!("unterminated char at byte {start}"));
        }
        if bytes[prefix] == b'\'' && prefix + 1 < bytes.len() {
            let first = source[prefix + 1..]
                .chars()
                .next()
                .expect("nonempty scalar");
            let end = prefix + 1 + first.len_utf8();
            if first == '\\' || bytes.get(end) == Some(&b'\'') {
                at = quoted_end(bytes, prefix, b'\'')?;
                let range = start..at;
                blank(&mut code, range.clone());
                literals.push(range);
                continue;
            }
            // A lifetime/label is code, not an arbitrarily long char literal.
        }
        at += 1;
    }
    Ok(Lexed {
        original: source.to_string(),
        comments_blank: String::from_utf8(comments_blank).expect("blanked UTF-8"),
        code: String::from_utf8(code).expect("blanked UTF-8"),
        literals,
        comments,
    })
}

/// Read and lex a source file without swallowing either I/O or lexical errors.
pub fn read_source(path: &Path) -> io::Result<Lexed> {
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("source symlink: {}", path.display()),
        ));
    }
    let source = fs::read_to_string(path)?;
    lex(&source).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {error}", path.display()),
        )
    })
}

/// Whether `source` holds `word` as a whole identifier, in code or in prose.
///
/// A source audit asks this before it parses a file: parsing is nearly all of its
/// time, and a file without the identifier cannot hold the item it looks for.
pub fn has_word(source: &str, word: &str) -> bool {
    let bytes = source.as_bytes();
    let joins = |byte: Option<&u8>| {
        byte.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || !b.is_ascii())
    };
    source.match_indices(word).any(|(at, _)| {
        !joins(at.checked_sub(1).and_then(|before| bytes.get(before)))
            && !joins(bytes.get(at + word.len()))
    })
}

/// Match a repository-relative source glob (`*`, `?`, and whole-segment `**`).
/// Audit scopes keep their semantic patterns; Cargo owns the available inputs.
pub fn glob_matches(pattern: &str, relative: &str) -> bool {
    fn segment(pattern: &[u8], text: &[u8]) -> bool {
        if pattern.is_empty() {
            return text.is_empty();
        }
        match pattern[0] {
            b'*' => {
                segment(&pattern[1..], text) || (!text.is_empty() && segment(pattern, &text[1..]))
            }
            b'?' => !text.is_empty() && segment(&pattern[1..], &text[1..]),
            byte => text.first() == Some(&byte) && segment(&pattern[1..], &text[1..]),
        }
    }
    fn components(pattern: &[&str], text: &[&str]) -> bool {
        let Some((first, rest)) = pattern.split_first() else {
            return text.is_empty();
        };
        if *first == "**" {
            components(rest, text) || (!text.is_empty() && components(pattern, &text[1..]))
        } else {
            !text.is_empty()
                && segment(first.as_bytes(), text[0].as_bytes())
                && components(rest, &text[1..])
        }
    }
    let pattern = pattern.strip_prefix(":(glob)").unwrap_or(pattern);
    components(
        &pattern.split('/').collect::<Vec<_>>(),
        &relative.split('/').collect::<Vec<_>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the common lexer preserves byte positions while distinguishing nested comments, strings, Unicode chars and lifetimes
    #[test]
    fn lexical_views_keep_real_code_and_ignore_quoted_or_commented_needles() {
        let text="/* outer /* inner */ #[test] */\nlet raw=br###\"/* #[test] */\n\\\"###;\nlet c='🦀'; let byte=b'\\n'; let s=\"\\\" // text\";\nfn actual<'a>(x:&'a str) { } // tail\n";
        let source = lex(text).unwrap();
        assert_eq!(source.code().len(), text.len());
        assert_eq!(source.without_comments().len(), text.len());
        assert_eq!(
            source.code().bytes().filter(|byte| *byte == b'\n').count(),
            text.bytes().filter(|byte| *byte == b'\n').count()
        );
        assert!(!source.code().contains("#[test]"));
        assert!(!source.without_comments().contains("outer"));
        assert!(source.without_comments().contains("/* #[test] */"));
        assert!(source.code().contains("actual<'a>"));
        assert!(source
            .string_values()
            .iter()
            .any(|value| value.contains("#[test]")));
        for truncated in [
            "/* open /* nested */",
            "r##\"open\"#",
            "\"open",
            "'\\u{1f980}",
        ] {
            assert!(lex(truncated).is_err(), "{truncated}");
        }
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=only actual line comments carry annotations; raw strings and nested block comments cannot launder taxonomy markers
    #[test]
    fn line_comment_identity_does_not_accept_block_comments_or_literals() {
        let text = "/* // fake */ let s=r#\"// fake\"#; // real\n";
        let source = lex(text).unwrap();
        let hits: Vec<_> = text
            .match_indices("//")
            .map(|(at, _)| source.line_comment_at(at))
            .collect();
        assert_eq!(hits, vec![false, false, true]);
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=comments() types every actual comment as rustdoc does (plain, outer, inner; line and block; four slashes plain), doc_before walks over attributes and plain comments to the item's outer doc, stopping at code, without_delimiters keeps every comment's prose without its delimiters, and inner_docs_as_plain demotes only inner docs
    #[test]
    fn comments_are_typed_the_way_rustdoc_reads_them() {
        let text="//! inner\n/// outer one\n// plain\n#[derive(Debug, PartialEq)]\n/** outer block */\n#[cfg(test)]\nstruct S;\n//// four\n/*! inner block */ /**/ /*** stars */\nlet s=\"/// not a comment\";\nfn f() {}\n";
        let source = lex(text).unwrap();
        let kinds: Vec<_> = source
            .comments()
            .map(|c| (c.kind, c.block, c.line, c.text))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (CommentKind::InnerDoc, false, 1, " inner"),
                (CommentKind::OuterDoc, false, 2, " outer one"),
                (CommentKind::Plain, false, 3, " plain"),
                (CommentKind::OuterDoc, true, 5, " outer block "),
                (CommentKind::Plain, false, 8, "// four"),
                (CommentKind::InnerDoc, true, 9, " inner block "),
                (CommentKind::Plain, true, 9, ""),
                (CommentKind::Plain, true, 9, "** stars ")
            ]
        );
        let doc: Vec<_> = source
            .doc_before(text.find("struct S").unwrap())
            .into_iter()
            .map(|c| c.text)
            .collect();
        assert_eq!(doc, vec![" outer one", " outer block "]);
        assert!(
            source.doc_before(text.find("fn f").unwrap()).is_empty(),
            "code between ends the block"
        );
        assert_eq!(
            lex("a /* x */ b // y\n/// z\nc\n")
                .unwrap()
                .without_delimiters(),
            "a   x  b   y\n  z\nc\n"
        );
        assert_eq!(
            lex("//! m\n/*! b */\n/// d\nfn f() {}\n")
                .unwrap()
                .inner_docs_as_plain(),
            "//  m\n/*  b */\n/// d\nfn f() {}\n"
        );
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=a word is a whole identifier: at the ends of the text and next to punctuation it counts, inside a longer identifier it does not
    #[test]
    fn a_word_is_a_whole_identifier() {
        for text in [
            "env",
            "use std::env;",
            "r#env",
            "std::{env, fs}",
            "environment env",
        ] {
            assert!(has_word(text, "env"), "{text}");
        }
        for text in [
            "",
            "environment",
            "openapp_env::var",
            "env_flag",
            "environnement",
        ] {
            assert!(!has_word(text, "env"), "{text}");
        }
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=source walking errors and symlinks fail closed; sorted real Rust inputs remain enrolled while build outputs are excluded
    #[test]
    fn walker_reports_missing_inputs_and_orders_sources() {
        let root = std::env::temp_dir().join(format!(
            "openapp-walk-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("target")).unwrap();
        fs::create_dir(root.join("nested")).unwrap();
        fs::write(root.join("b.rs"), "fn b() {}").unwrap();
        fs::write(root.join("nested/a.rs"), "fn a() {}").unwrap();
        fs::write(root.join("target/hidden.rs"), "fn hidden() {}").unwrap();
        let mut files = Vec::new();
        collect_rs_files(&root, &mut files).unwrap();
        assert_eq!(files, vec![root.join("b.rs"), root.join("nested/a.rs")]);
        assert!(collect_rs_files(&root.join("missing"), &mut Vec::new()).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("b.rs"), root.join("alias.rs")).unwrap();
            assert!(collect_rs_files(&root, &mut Vec::new()).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=workspace resolution reads the Cargo table instead of trusting a quoted workspace marker or pathname
    #[test]
    fn root_resolution_reads_a_real_workspace_table() {
        let root = std::env::temp_dir().join(format!(
            "openapp-root-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("member")).unwrap();
        fs::write(root.join("Cargo.toml"), "[workspace]\nmembers=[]\n").unwrap();
        fs::write(
            root.join("member/Cargo.toml"),
            "[package]\nname='member'\nversion='0.1.0'\ndescription='[workspace]'\n",
        )
        .unwrap();
        assert_eq!(
            workspace_root(&root.join("member")).unwrap(),
            root.canonicalize().unwrap()
        );
        fs::write(root.join("member/Cargo.toml"), "not a manifest").unwrap();
        assert!(workspace_root(&root.join("member")).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
