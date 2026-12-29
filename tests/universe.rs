//! The list of packages and their instructions.

use scrptor::model::Document;
use scrptor::universe::{Piece, example, import, parse, pieces, search};

const LIST: &str = r#"[
{"name":"drawing","version":"0.2.0","description":"Draw trees","authors":["A B <x@y>"],"license":"MIT","keywords":["Diagram"]},
{"name":"drawing","version":"0.10.0","description":"Draw trees and more","authors":["A B <x@y>"],"license":"MIT","keywords":["Diagram"]},
{"name":"drawing","version":"9.0.0","description":"For the future","compiler":"99.0.0"},
{"name":"broken"},
{"name":"my-thesis","version":"1.0.0","description":"A thesis","categories":["thesis"],"template":{"path":"t","entrypoint":"m.typ"}},
{"name":"thesis","version":"1.0.0","description":"Another","categories":["book"],"template":{"path":"t","entrypoint":"m.typ"}}
]"#;

#[test]
fn list_and_search() {
    let list = parse(LIST.as_bytes()).unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].spec(), "@preview/drawing:0.10.0");
    assert_eq!(list[0].authors, ["A B"]);
    let names = |templates, category, query| -> Vec<&str> {
        let found = search(&list, templates, category, query);
        found.into_iter().map(|i| &list[i].name[..]).collect()
    };
    assert_eq!(names(false, None, ""), ["drawing"]);
    assert_eq!(names(false, None, "TREES diagram"), ["drawing"]);
    assert_eq!(names(true, None, "thesis"), ["thesis", "my-thesis"]);
    assert_eq!(names(true, None, "my thesis"), ["my-thesis"]);
    assert_eq!(names(true, Some("book"), ""), ["thesis"]);
    assert!(names(true, None, "trees").is_empty());
}

#[test]
fn instructions_without_a_browser() {
    let text = "<p align=\"center\">\n<img src=\"a.svg\"></p>\n\n# Title\n\n[![badge](x)\n](y)\nSome **bold**\n`f(<string>)` and _this_ [a link](http://x), [b][c].\n\n[c]: http://x\n\n- one\n- two\n\n```typ\n#import \"@preview/drawing:0.1.0\": tree\n#set page(width: auto)\n#tree()\n```\n";
    let found = pieces(text);
    let code = "#import \"@preview/drawing:0.1.0\": tree\n#set page(width: auto)\n#tree()";
    assert_eq!(
        found,
        [
            Piece::Title("Title".into()),
            Piece::Text("Some bold f(<string>) and this a link, b.".into()),
            Piece::Text("• one\n• two".into()),
            Piece::Code(code.into(), true),
        ]
    );
    let package = &parse(LIST.as_bytes()).unwrap()[0];
    let line = "#import \"@preview/drawing:0.10.0\": tree";
    assert_eq!(
        example(package, code),
        (vec![line.into()], "#tree()".into())
    );
    assert_eq!(import(package, &found), line);
    assert_eq!(
        import(package, &[]),
        "#import \"@preview/drawing:0.10.0\": *"
    );
}

#[test]
fn imports_go_first() {
    let add = |text: &str| {
        let mut doc = Document::new(text);
        doc.set_caret(text.len(), false);
        doc.add_import("#import \"@preview/b:1.0.0\"").unwrap();
        assert_eq!(doc.caret(), doc.text().len());
        doc.text().to_owned()
    };
    let new = "#import \"@preview/b:1.0.0\"";
    assert_eq!(add("Text"), format!("{new}\n\nText"));
    assert_eq!(
        add("#set page()\n\nText"),
        format!("{new}\n#set page()\n\nText")
    );
    assert_eq!(
        add("// a\n#import \"x.typ\": * // b\n#set page()"),
        format!("// a\n#import \"x.typ\": * // b\n{new}\n#set page()")
    );
    assert_eq!(add(&format!("{new}\nText")), format!("{new}\nText"));
}
