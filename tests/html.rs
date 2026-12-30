//! Text from and to other programs.

use scrptor::html::{from_typst, to_typst};
use scrptor::model::Document;

fn read(html: &str, typst: &str) {
    assert_eq!(to_typst(html).as_deref(), Some(typst), "from {html:?}");
}

#[test]
fn text_of_a_browser() {
    read(
        "<meta charset='utf-8'><h2>Title</h2>\n<p>See <a href=\"https://a.org/?x=1&amp;y=2\">this\npage</a>, \
         <strong>bold </strong>and par<em>tial</em>.</p>",
        "== Title\n\nSee #link(\"https://a.org/?x=1&y=2\")[this page], *bold* and par#emph[tial].",
    );
    read(
        "<ul>\n<li>one</li>\n<li><p>two</p><ol><li>in</li></ol></li>\n</ul><blockquote><p>a</p><p>b</p></blockquote>",
        "- one\n- two\n  + in\n\n#quote(block: true)[a\n\nb]",
    );
    read(
        "<pre><code>let x;\n  y</code></pre>",
        "```\nlet x;\n  y\n```",
    );
    read("H<sub>2</sub>O <code>f(x)</code>", "H#sub[2]O `f(x)`");
}

#[test]
fn text_of_a_word_processor() {
    // The lists are paragraphs with a sign of their own.
    let item = |level: usize, sign: &str, words: &str| {
        format!(
            "<p class=MsoListParagraph style='mso-list:l0 level{level} lfo1'><![if !supportLists]>\
             <span>{sign}<span>&nbsp;&nbsp; </span></span><![endif]>{words}<o:p></o:p></p>"
        )
    };
    let list = item(1, "·", "First") + &item(2, "1.", "Second");
    let html = format!(
        "<html><head><style><!-- p {{ a: b }} --></style></head><body><!--StartFragment-->\
         <p class=MsoNormal>Some <b>bold</b>.<o:p></o:p></p>{list}<!--EndFragment--></body></html>"
    );
    read(&html, "Some *bold*.\n\n- First\n  + Second");
    read(
        "<b style=\"font-weight:normal\"><p><span style=\"font-weight:700\">a</span> \
         <span style=\"font-style:italic\">b</span></p></b>",
        "*a* _b_",
    );
}

#[test]
fn lists_of_word_without_conditions() {
    let item = |sign: &str, words: &str| {
        format!(
            "<p style='mso-list:l1 level1 lfo2'><!--[if !supportLists]--><span style='mso-list: Ignore'>             {sign}<span>&nbsp;&nbsp; </span></span><!--[endif]-->{words}</p>"
        )
    };
    read(
        &(item("1.", "Alpha") + &item("2.", "Beta")),
        "+ Alpha\n+ Beta",
    );
    read(&(item("·", "Alpha") + "<p>End</p>"), "- Alpha\n\nEnd");
}

#[test]
fn code_with_its_language() {
    read(
        "<pre><code class=\"hljs language-python\">a = 1</code></pre><pre>b</pre>",
        "```python\na = 1\n```\n\n```\nb\n```",
    );
    read("<pre class=lang-c++>a</pre>", "```c++\na\n```");
    // Not a name.
    read("<pre class='language-a`b'>a</pre>", "```\na\n```");
}

#[test]
fn terms() {
    read(
        "<dl><dt>Resin</dt><dd>It <b>glows</b>.</dd><dt>a: b</dt><dd><p>x</p><p>y</p></dd></dl><p>End</p>",
        "/ Resin: It *glows*.\n/ #[a: b]: x \\ y\n\nEnd",
    );
}

#[test]
fn tables() {
    read(
        "<table><tr><th>A</th><th>B</th></tr><tr><td colspan=2>x</td></tr></table>",
        "#figure(table(\n  columns: (1fr, 1fr),\n  table.header([A], [B]),\n  table.cell(colspan: 2)[x],\n))",
    );
    // Merged cells, also larger than the table, and a row that is too short.
    read(
        "<table><tr><td rowspan=2>a</td><td>b</td><td>c</td></tr><tr><td colspan=2>d</td></tr>\
         <tr><td rowspan=5>e</td></tr></table>",
        "#figure(table(\n  columns: (1fr, 1fr, 1fr),\n  table.cell(rowspan: 2)[a], [b], [c],\n  \
         table.cell(colspan: 2)[d],\n  [e], [], [],\n))",
    );
}

#[test]
fn nothing_to_keep() {
    for html in [
        "just <span>words</span>",
        "",
        "<p> </p>",
        "a &lt; b",
        "<table></table>",
    ] {
        assert_eq!(to_typst(html), None, "{html:?}");
    }
    // The lines of an editor of code are better in the plain text.
    let code = "<div style=\"font-family: monospace; white-space: pre;\"><b>a</b></div>";
    assert_eq!(to_typst(code), None);
}

#[test]
fn signs_are_words() {
    read(
        "<p>#a *b* _c_ $d</p><p>- e</p><p>1. f</p>",
        "\\#a \\*b\\* \\_c\\_ \\$d\n\n\\- e\n\n1\\. f",
    );
    read(
        "<u>a</u>(b) <u>c</u>.d",
        "#underline[a]\\(b) #underline[c]\\.d",
    );
}

#[test]
fn broken_html_is_read_as_well() {
    for html in [
        "<b>x",
        "</p></b><i>x",
        "<a href=>x</a><",
        "<td><li><tr></table>x<b>y",
        "<b a=\"x",
    ] {
        let _ = to_typst(html);
    }
}

#[test]
fn back_to_html() {
    let check = |typst: &str, html: &str| assert_eq!(from_typst(typst), html, "from {typst:?}");
    check(
        "= A & b\n\nSome *bold* and _it_ #underline[u].",
        "<h1>A &amp; b</h1><p>Some <b>bold</b> and <i>it</i> <u>u</u>.</p>",
    );
    check(
        "- a\n  + b\n- c",
        "<ul><li>a<ol><li>b</li></ol></li><li>c</li></ul>",
    );
    check(
        "#figure(table(columns: 2, [a], [b], table.cell(colspan: 2)[c]), caption: [d])",
        "<table><tr><td>a</td><td>b</td></tr><tr><td colspan=\"2\">c</td></tr></table><p>d</p>",
    );
    check(
        "#place(top + center, float: true)[= T\n\nA]\n\n#align(right)[r]\n\n#par(justify: true)[j]",
        "<h1 style=\"text-align:center\">T</h1><p style=\"text-align:center\">A</p>\
         <p style=\"text-align:right\">r</p><p style=\"text-align:justify\">j</p>",
    );
    check("#columns(2)[a\n\nb]", "<p>a</p><p>b</p>");
    check(
        "#text(size: 14pt, fill: rgb(\"#ff0000\"))[a] #text(red)[b] #text(font: \"Arial\")[c] #text(lang: \"it\")[d]",
        "<p><span style=\"font-size:14pt;color:#ff0000\">a</span> <span style=\"color:#ff4136\">b</span> \
         <span style=\"font-family:'Arial'\">c</span> d</p>",
    );
    check(
        "#link(\"https://a.org\")[x] #set text(red)",
        "<p><a href=\"https://a.org\">x</a></p>",
    );
}

#[test]
fn pasted_among_words() {
    let paste = |text: &str, at: usize, html: &str| {
        let mut document = Document::new(text);
        document.set_caret(at, false);
        document.paste_html(html, "plain").unwrap();
        document.text().to_owned()
    };
    assert_eq!(paste("one two", 4, "<b>x</b> "), "one #strong[x]two");
    // A quote is a paragraph of its own.
    assert_eq!(
        paste("one two", 4, "<blockquote>q</blockquote>"),
        "one \n\n#quote(block: true)[q]\n\ntwo"
    );
    // Where paragraphs cannot be, only the words.
    assert_eq!(paste("*ab*", 2, "<p>x</p><p>y</p>"), "*aplainb*");
}

#[test]
fn levels_of_a_list_that_make_no_sense() {
    for level in ["0", "9999999999999999999", "400"] {
        let page = format!("<p style=\"mso-list:l0 level{level} lfo1\">word</p>");
        let text = to_typst(&page);
        assert!(format!("{text:?}").contains("word"));
    }
}

#[test]
fn notes_of_the_word_processors() {
    // Word puts them under the text, each number a link to the other one.
    let number = |from: &str, to: &str| {
        format!(
            "<a style='mso-footnote-id:ftn1' href=\"#{to}\"\nname=\"{from}\" title=\"\">\
             <span class=MsoFootnoteReference><span style='mso-special-character:\nfootnote'>\
             <![if !supportFootnotes]><span class=MsoFootnoteReference>[1]</span><![endif]></span></span></a>"
        )
    };
    let html = format!(
        "<p class=MsoNormal>With <b>a note</b>{} and more.<o:p></o:p></p>\n\
         <div style='mso-element:footnote-list'><![if !supportFootnotes]><br clear=all>\n\n\
         <hr align=left size=1 width=\"33%\">\n\n<![endif]>\n\n\
         <div style='mso-element:footnote' id=ftn1>\n\n\
         <p class=MsoFootnoteText>{}\nThe <i>words</i> of it.<o:p></o:p></p>\n\n</div>\n\n</div>",
        number("_ftnref1", "_ftn1"),
        number("_ftn1", "_ftnref1"),
    );
    read(
        &html,
        "With *a note*#footnote[The _words_ of it.] and more.",
    );
    // LibreOffice.
    read(
        "<p>First<a class=\"sdfootnoteanc\" name=\"sdfootnote1anc\" href=\"#sdfootnote1sym\"><sup>1</sup></a>\n\
         and second<a class=\"sdfootnoteanc\" name=\"sdfootnote2anc\" href=\"#sdfootnote2sym\"><sup>2</sup></a>.</p>\n\
         <div id=\"sdfootnote1\"><p class=\"sdfootnote\"><a class=\"sdfootnotesym\" name=\"sdfootnote1sym\" \
         href=\"#sdfootnote1anc\">1</a>One.</p>\n</div>\n\
         <div id=\"sdfootnote2\"><p class=\"sdfootnote\"><a class=\"sdfootnotesym\" name=\"sdfootnote2sym\" \
         href=\"#sdfootnote2anc\">2</a>Two\n\tlines.</p>\n</div>",
        "First#footnote[One.] and second#footnote[Two lines.].",
    );
    // Without its words the number is all there is.
    read(
        "<p>First<a href=\"#sdfootnote1sym\"><sup>1</sup></a>.</p>",
        "First#super[1].",
    );
    // What goes out comes back.
    let typst = "One#footnote[A _note_.] and two#footnote[Another.].";
    let html = from_typst(typst);
    assert!(
        html.contains("<i>note</i>") && html.contains("id=\"ftn2\""),
        "{html}"
    );
    read(&html, typst);
}

#[test]
fn comments_of_word_are_not_text() {
    read(
        "<p class=MsoNormal><b>Some</b> <a style='mso-comment-reference:AB_1'>words</a><span \
         class=MsoCommentReference><span style='font-size:8.0pt'><![if !supportAnnotations]><a \
         class=msocomanchor id=\"_anchor_1\" href=\"#_msocom_1\">[AB1]</a><![endif]></span></span>.</p>\n\
         <div style='mso-element:comment-list'><![if !supportAnnotations]>\n<hr class=msocomoff \
         align=left size=1 width=\"33%\">\n<![endif]><div style='mso-element:comment'><div id=\"_com_1\" \
         class=msocomtxt><p class=MsoCommentText>Really?</p></div></div></div>",
        "*Some* words.",
    );
}

#[test]
fn words_marked_with_a_pen() {
    read(
        "<p>Some <span style='background:yellow;mso-highlight:yellow'>marked</span> words</p>",
        "Some #highlight[marked] words",
    );
    read(
        "<p>Some <span style=\"background: #ffff00\">marked</span> \
         <span style=\"background-color: rgb(255, 255, 255)\">words</span></p>",
        "Some #highlight[marked] words",
    );
}

#[test]
fn numbers_of_a_spreadsheet() {
    read(
        "<table><tr><td>One</td><td>1.234,50</td></tr><tr><td>1. Two</td><td>2.5</td></tr></table>",
        "#figure(table(\n  columns: (1fr, 1fr),\n  [One], [1.234,50],\n  [1\\. Two], [2.5],\n))",
    );
}
