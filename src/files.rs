//! What a text file has besides its words, to write it back as it was, and how it is
//! written so that nothing is lost.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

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

/// Tells a version of a file from another: when it was written and how long it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version(String);

impl Version {
    /// The version of a file as it is now.
    pub fn of(path: &Path) -> io::Result<Self> {
        Ok(Self::from(&fs::metadata(path)?))
    }

    /// One that was put aside, or given by who keeps the file.
    pub fn known(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&Metadata> for Version {
    fn from(data: &Metadata) -> Self {
        let time = data.modified().ok();
        let time = time.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        let time = time.map_or(0, |time| time.as_nanos());
        Self(format!("{time} {}", data.len()))
    }
}

/// The content of a file and its version.
pub fn read(path: &Path) -> io::Result<(Vec<u8>, Version)> {
    let mut file = File::open(path)?;
    // Before the content: if somebody is writing it, the version will be another.
    let version = Version::from(&file.metadata()?);
    let mut content = Vec::new();
    file.read_to_end(&mut content)?;
    Ok((content, version))
}

/// Writes a whole file. If it cannot be done, for example because the disk is full, the
/// old one is still there. A link goes on leading to its file, which keeps its
/// permissions; one that can only be read is refused.
pub fn write(path: &Path, content: &[u8]) -> io::Result<Version> {
    let path = &followed(path);
    let old = match fs::metadata(path) {
        Ok(data) => Some(data),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    if let Some(old) = &old {
        // The folder may allow what the file does not.
        let mut file = OpenOptions::new().write(true).open(path)?;
        if !old.is_file() {
            file.write_all(content)?;
            return Version::of(path);
        }
        if has_other_names(old) {
            return write_inside(path, content);
        }
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // The name may already be as long as it can be.
    let name: String = name.chars().take(40).collect();
    let new = path.with_file_name(format!(".{name}.{}.new", std::process::id()));
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&new) {
        Ok(file) => file,
        // Files cannot be added to the folder, but this one can be written.
        Err(error) if old.is_some() && error.kind() != io::ErrorKind::StorageFull => {
            return write_inside(path, content);
        }
        Err(error) => return Err(error),
    };
    if let Some(old) = &old
        && dress(&file, old).is_err()
    {
        let _ = fs::remove_file(&new);
        return write_inside(path, content);
    }
    let done = file
        .write_all(content)
        .and_then(|()| file.sync_all())
        .and_then(|()| file.metadata())
        .and_then(|data| fs::rename(&new, path).map(|()| Version::from(&data)));
    done.inspect_err(|_| {
        let _ = fs::remove_file(&new);
    })
}

/// The file a link leads to, also if it is not there.
fn followed(path: &Path) -> PathBuf {
    let mut path = path.to_owned();
    // More links than any system follows are a circle.
    for _ in 0..40 {
        let Ok(target) = fs::read_link(&path) else {
            break;
        };
        path = match path.parent() {
            Some(folder) => folder.join(target),
            None => target,
        };
    }
    path
}

/// Whether the file is also elsewhere: a new one in its place would divide them.
fn has_other_names(data: &Metadata) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::nlink(data) > 1;
    #[cfg(not(unix))]
    false
}

/// Gives a new file the owner and the permissions of the old one.
fn dress(file: &File, old: &Metadata) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, fchown};
        let new = file.metadata()?;
        if (new.uid(), new.gid()) != (old.uid(), old.gid()) {
            fchown(file, Some(old.uid()), Some(old.gid()))?;
        }
    }
    file.set_permissions(old.permissions())
}

/// Writes over the content of a file that cannot be replaced. If there is no room, puts
/// back what was there.
fn write_inside(path: &Path, content: &[u8]) -> io::Result<Version> {
    let old = fs::read(path)?;
    let put = |content: &[u8]| {
        // Not emptied before: the room it has is not given away.
        let mut file = OpenOptions::new().write(true).open(path)?;
        file.write_all(content)?;
        file.set_len(content.len() as u64)?;
        file.sync_all()?;
        file.metadata()
    };
    match put(content) {
        Ok(data) => Ok(Version::from(&data)),
        Err(error) => {
            let _ = put(&old);
            Err(error)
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
