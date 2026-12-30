//! The document as a screen reader gets it.

use scrptor::model::Document;
use scrptor::reading::Piece;

fn read(text: &str) -> String {
    let reading = Document::new(text).reading();
    reading.text(0..reading.len())
}

#[test]
fn only_the_words_are_read() {
    let text =
        "#set text(lang: \"en\")\n\n= Title\n\nA *bold* caf\\#é,\nsame line.\n\n- one\n- two\n";
    assert_eq!(read(text), "Title\nA bold caf#é, same line.\none\ntwo");
    assert_eq!(read(""), "");
}

#[test]
fn cells_and_notes_are_apart() {
    let read = read("Before#footnote[A note] after.\n\n#table(columns: 2, [a], [b])\n");
    for part in ["A note", "\na\nb"] {
        assert!(read.contains(part), "{read:?}");
    }
}

#[test]
fn letters_and_places_go_both_ways() {
    let text = "= Città\n\nA *bo* è \\# #underline[so]\n\nEnd";
    let reading = Document::new(text).reading();
    for (letter, c) in reading.text(0..reading.len()).chars().enumerate() {
        let place = reading.place(letter);
        assert!(text.is_char_boundary(place));
        if c.is_alphabetic() {
            assert!(text[place..].starts_with(c), "{c} at {place}");
            assert_eq!(reading.letter(place), letter);
        }
    }
    assert_eq!(reading.letter(text.len()), reading.len());
    // After the last letter of a paragraph, before the end of its line.
    assert_eq!(reading.letter(text.find("\n\n").unwrap()), 5);
}

#[test]
fn pieces_around_a_letter() {
    let reading = Document::new("One two. Three\n\nFour").reading();
    let piece = |at, piece| reading.text(reading.around(at, piece));
    assert_eq!(piece(5, Piece::Letter), "w");
    assert_eq!(piece(5, Piece::Word), "two");
    assert_eq!(piece(0, Piece::Word), "One ");
    assert_eq!(piece(3, Piece::Word), "One ");
    assert_eq!(piece(5, Piece::Sentence), "One two. ");
    assert_eq!(piece(10, Piece::Sentence), "Three\n");
    assert_eq!(piece(10, Piece::Paragraph), "One two. Three\n");
    assert_eq!(piece(15, Piece::Paragraph), "Four");
    assert_eq!(piece(99, Piece::Word), "Four");
    assert_eq!(piece(99, Piece::Letter), "");
}

#[test]
fn only_what_changed_is_said() {
    let reading = |text| Document::new(text).reading();
    assert_eq!(reading("one two").changed(&reading("one a two")), (4, 4, 6));
    assert_eq!(reading("aaa").changed(&reading("aa")), (2, 3, 2));
    assert_eq!(reading("same").changed(&reading("*same*")), (4, 4, 4));
}
