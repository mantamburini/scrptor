//! What a text file has besides its words, to write it back as it was.

/// The mark at the start of the file and the end of its lines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shape {
    mark: bool,
    /// Lines end as in Windows files, `\r\n`.
    windows: bool,
}

impl Shape {
    /// The text with plain ends of line, and the shape it had. If the ends are of both
    /// kinds, the one of most lines counts.
    pub fn read(content: &str) -> (Self, String) {
        let bare = content.strip_prefix('\u{feff}');
        let mark = bare.is_some();
        let text = bare.unwrap_or(content);
        let (all, windows) = (text.matches('\n').count(), text.matches("\r\n").count());
        let shape = Self {
            mark,
            windows: windows * 2 > all,
        };
        (shape, text.replace("\r\n", "\n"))
    }

    /// The content of the file with this text.
    pub fn write(self, text: &str) -> String {
        let mark = if self.mark { "\u{feff}" } else { "" };
        match self.windows {
            true => format!("{mark}{}", text.replace('\n', "\r\n")),
            false => format!("{mark}{text}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Shape;

    #[test]
    fn files_are_written_as_they_were() {
        for content in ["", "a", "a\nb\n", "a\r\nb\r\n", "\u{feff}a\r\n\r\nb"] {
            let (shape, text) = Shape::read(content);
            assert!(!text.contains('\r') && !text.contains('\u{feff}'));
            assert_eq!(shape.write(&text), content);
        }
        let (shape, text) = Shape::read("a\r\nb\nc\r\n");
        assert_eq!(shape.write(&text), "a\r\nb\r\nc\r\n");
    }
}
