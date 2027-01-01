//! Pasted HTML knows every block tag that the HTML in a Markdown text does:
//! no two blocks run together, and blocks in blocks leave no blank lines.
use openapp_text::{normalize_html, BytePos, StyledTextModel, TextModel};

fn text(html: &str) -> String {
    normalize_html(html).as_str().to_owned()
}

#[test]
fn neighbouring_blocks_never_run_together() {
    assert_eq!(
        text("<dl><dt>Name</dt><dd>Ann</dd><dt>Age</dt><dd>30</dd></dl>"),
        "Name\nAnn\nAge\n30"
    );
    for tag in [
        "p",
        "div",
        "center",
        "h1",
        "h6",
        "ul",
        "ol",
        "li",
        "dl",
        "dt",
        "dd",
        "table",
        "tr",
        "blockquote",
        "pre",
        "details",
        "summary",
        "section",
        "article",
        "header",
        "footer",
        "figure",
        "figcaption",
    ] {
        assert_eq!(
            text(&format!("<{tag}>a</{tag}><{tag}>b</{tag}>")),
            "a\nb",
            "{tag}"
        );
        assert_eq!(text(&format!("a<{tag}>b</{tag}>c")), "a\nb\nc", "{tag}");
    }
    assert_eq!(text("a<hr>b"), "a\nb");
}

#[test]
fn text_after_a_list_or_a_table_starts_a_line() {
    assert_eq!(text("<ul><li>a</li><li>b</li></ul>after"), "a\nb\nafter");
    assert_eq!(text("<table><tr><td>a</td></tr></table> after"), "a\nafter");
}

#[test]
fn blocks_in_blocks_leave_no_blank_line_but_empty_paragraphs_do() {
    assert_eq!(
        text("a<section><ul><li>b</li></ul></section><article><p>c</p></article>"),
        "a\nb\nc"
    );
    assert_eq!(text("<ul><li>a</li><li> <b>b</b></li></ul>"), "a\nb");
    assert_eq!(text("<p>a</p><p></p><p>b</p>"), "a\n\nb");
    assert_eq!(text("<section>a</section>"), "a");
}

#[test]
fn preformatted_text_keeps_its_spaces_on_its_new_line() {
    assert_eq!(text("<p>a</p><pre>  b\n  c</pre>d"), "a\n  b\n  c\nd");
}

#[test]
fn inserted_text_is_underlined_and_either_tag_ends_it() {
    let made = normalize_html("<ins>new</ins> old");
    let marked: Vec<bool> = made
        .runs_in(BytePos(0)..TextModel::len(&made))
        .map(|(_, style)| style.underline)
        .collect();
    assert_eq!((made.as_str(), marked), ("new old", vec![true, false]));
}
