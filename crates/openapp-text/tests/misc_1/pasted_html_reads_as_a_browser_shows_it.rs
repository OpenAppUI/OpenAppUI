//! Pasted HTML is the text a browser shows for it, not the way its source is
//! written.
use openapp_text::{normalize_html, BytePos, StyledString, StyledTextModel, TextModel};

fn text(html: &str) -> String {
    normalize_html(html).as_str().to_owned()
}

/// The text with `*` around what is bold.
fn bold(html: &str) -> String {
    let text: StyledString = normalize_html(html);
    let mut shown = String::new();
    for (range, style) in text.runs_in(BytePos(0)..text.len()) {
        let words = text.text_slice(range);
        shown.push_str(&match style.bold {
            true => format!("*{words}*"),
            false => words.into_owned(),
        });
    }
    shown
}

#[test]
fn the_line_ends_and_indents_of_the_source_are_one_space_or_none() {
    let source = "\n<p>Hello\n      <b> world</b>\n  </p>\n    <p>Second   one</p>\n";
    assert_eq!(text(source), "Hello world\nSecond one");
    let list = "<ul>\n  <li>one</li>\n  <li>\n    two\n  </li>\n</ul>\n<p>after</p>";
    assert_eq!(text(list), "one\ntwo\nafter");
    assert_eq!(text("a <br>\n  b"), "a\nb");
    // The space keeps the style of the place it was written in.
    assert_eq!(bold("a <b> b</b>"), "a *b*");
    assert_eq!(bold("a<b> b</b>"), "a* b*");
    // A part of a line can begin and end in a space.
    assert_eq!(text("<span> part </span>"), " part ");
    // These are no such spaces.
    assert_eq!(text("a&nbsp;&nbsp; b"), "a\u{a0}\u{a0} b");
}

#[test]
fn text_that_says_so_keeps_its_spaces() {
    let code = "<div style=\"white-space: pre;\"><div><span>if x {</span></div>\
                <div><span>    y</span></div></div>";
    assert_eq!(text(code), "if x {\n    y");
    let wrapped = "<span style=\"white-space:pre;white-space:pre-wrap\">a  b\nc </span>d";
    assert_eq!(text(wrapped), "a  b\nc d");
    let lines = "<p style=\"white-space: pre-line\">a   b\n   c</p>";
    assert_eq!(text(lines), "a b\nc");
    let normal =
        "<div style=\"white-space:pre\">a  b<p style=\"white-space:normal\">c  d</p></div>";
    assert_eq!(text(normal), "a  b\nc d");
    assert_eq!(text("<pre>a&#13;&#10;b&#13;c\t d</pre>"), "a\nb\nc\t d");
}

#[test]
fn the_cells_of_a_row_have_tabs_between_them() {
    let table = "<table>\n <tr>\n  <th>a</th>\n  <td>b</td>\n </tr>\n <tr>\n  <td>c</td>\n  \
                 <td>d</td>\n </tr>\n</table>after";
    assert_eq!(text(table), "a\tb\nc\td\nafter");
    // Word writes a paragraph in every cell.
    let word = "x<table><tr><td><p>a</p></td><td><p>b</p><p>c</p></td></tr>\
                <tr><td><p>d<br></p></td><td><p>e</p></td></tr></table>";
    assert_eq!(text(word), "x\na\tb\nc\nd\te");
    let gaps = "x<table><tr><td></td><td>b</td><td> </td><td>d</td></tr>\
                <tr><td>e</td><td></td></tr><tr><td>f</td></tr></table>";
    assert_eq!(text(gaps), "x\n\tb\t\td\ne\nf");
    let inner = "<table><tr><td><table><tr><td>a</td><td>b</td></tr></table></td><td>c</td></tr>\
                 <tr><td>d</td></tr></table>";
    assert_eq!(text(inner), "a\tb\tc\nd");
}

#[test]
fn a_line_break_at_the_end_of_a_block_adds_no_line() {
    assert_eq!(text("<div>a<br></div><div>b</div>"), "a\nb");
    assert_eq!(text("<div>a</div><div><br></div><div>b</div>"), "a\n\nb");
    assert_eq!(text("<p>a</p><br><p>b</p>"), "a\n\nb");
    assert_eq!(text("a<br><br>b<br>"), "a\n\nb\n");
    assert_eq!(
        text("<ul><li>a<ul><li>b</li></ul></li><li><p>c</p></li></ul>"),
        "a\nb\nc"
    );
}

#[test]
fn named_characters_are_read() {
    assert_eq!(
        text(
            "a &mdash; b&hellip; it&rsquo;s &eacute;t&eacute; &copy; &euro;5 &rarr; &alpha;&Omega;"
        ),
        "a — b… it’s été © €5 → αΩ"
    );
    assert_eq!(
        text("&nosuchname; &Eacute;&yuml;&AMP;"),
        "&nosuchname; Éÿ&AMP;"
    );
    // Pages written for Windows number them its way.
    assert_eq!(text("&#150;&#x93;&#148;&#128;"), "–“”€");
}

#[test]
fn a_sign_that_begins_no_tag_is_text() {
    assert_eq!(text("<p>5 < 6 and 7 > 2</p>"), "5 < 6 and 7 > 2");
    assert_eq!(text("i <3 this <b>a</b>"), "i <3 this a");
    assert_eq!(text("a<?xml:namespace prefix = o />b"), "ab");
}

#[test]
fn what_is_not_displayed_is_not_pasted() {
    let page = "<html><head><title>My page</title></head><body><p>x</p></body></html>";
    assert_eq!(text(page), "x");
    let hidden = "a<div style=\"display: none !important\">b<div>c</div><br>&amp;d</div>e";
    assert_eq!(text(hidden), "ae");
    // This one has no close tag to wait for.
    assert_eq!(text("a<img style=\"display:none\">b"), "ab");
}

#[test]
fn a_block_keeps_its_emphasis_and_not_the_fonts_of_its_page() {
    assert_eq!(bold("<h2>Title</h2><p>text</p>"), "*Title*\ntext");
    assert_eq!(bold("<h2 style=\"font-weight:400\">Title</h2>"), "Title");
    assert_eq!(
        bold("<table><tr><th>a</th><td>b</td></tr></table>"),
        "*a*\tb"
    );
    assert_eq!(bold("<p style=\"font-weight:700\">a<p>b"), "*a*\nb");
    assert_eq!(
        bold("<b><p style=\"font-style:italic\">a</p>b</b>"),
        "*a**\nb*"
    );
    let page = "<p style=\"color:#333;font-size:16px;font-family:Arial;background-color:#fff;\
                font-style:italic\">a</p>";
    let pasted = normalize_html(page);
    let style = pasted.style_at(BytePos(0));
    assert!(style.italic);
    assert_eq!(
        (style.color, style.highlight, style.font_size),
        (None, None, None)
    );
    assert_eq!(style.font_family, None);
}
