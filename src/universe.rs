//! The list of [Typst Universe](https://typst.app/universe): packages and templates
//! made by others, what they are and how they are used.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use typst::syntax::package::{PackageSpec, PackageVersion};
use typst_kit::downloader::{Downloader, SystemDownloader};
use typst_kit::packages::{FsPackages, SystemPackages, UniversePackages};

const REGISTRY: &str = "https://packages.typst.org/preview";
/// Where the packages are before they are published, one folder for each version.
const SOURCES: &str = "https://raw.githubusercontent.com/typst/packages/main/packages/preview";
/// The list changes a few times a day.
const FRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// The latest version of a package that works with this Typst.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub version: PackageVersion,
    pub description: String,
    pub authors: Vec<String>,
    pub license: String,
    pub categories: Vec<String>,
    /// Whether it is also the start of a new document.
    pub is_template: bool,
    /// What is looked for besides the name, in small letters.
    words: String,
    releases: usize,
}

impl Package {
    /// Its page on the web.
    pub fn page(&self) -> String {
        format!("https://typst.app/universe/package/{}", self.name)
    }

    /// How it is written in a document.
    pub fn spec(&self) -> String {
        let namespace = UniversePackages::NAMESPACE;
        format!("@{namespace}/{}:{}", self.name, self.version)
    }

    /// The line that makes all of it available.
    pub fn import(&self) -> String {
        format!("#import \"{}\": *", self.spec())
    }
}

/// The list kept at `cache` or, if it is missing, the one on the web. An old one is
/// used as it is: [`is_old`] tells when to call [`download`].
pub fn list(cache: &Path) -> Result<Vec<Package>, String> {
    match std::fs::read(cache).ok().map(|data| parse(&data)) {
        Some(Ok(packages)) if !packages.is_empty() => Ok(packages),
        _ => download(cache),
    }
}

/// Whether the list kept at `cache` is worth downloading again.
pub fn is_old(cache: &Path) -> bool {
    let time = cache.metadata().and_then(|data| data.modified());
    time.ok()
        .and_then(|time| time.elapsed().ok())
        .is_none_or(|age| age > FRESH)
}

/// Downloads the list and keeps it at `cache`.
pub fn download(cache: &Path) -> Result<Vec<Package>, String> {
    let data = get(&format!("{REGISTRY}/index.json"))?;
    let packages = parse(&data)?;
    if let Some(folder) = cache.parent() {
        // Without a copy the list still works.
        let partial = cache.with_extension("part");
        let _ = std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::write(&partial, &data))
            .and_then(|()| std::fs::rename(&partial, cache));
    }
    Ok(packages)
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let downloader = SystemDownloader::new("scrptor");
    downloader.download(&"", url).map_err(|e| e.to_string())
}

/// Reads the list; what cannot be read is skipped, so that a change in one package does
/// not hide the others. First come the ones with more releases: somebody looks after them.
pub fn parse(data: &[u8]) -> Result<Vec<Package>, String> {
    let all: Vec<Value> = serde_json::from_slice(data).map_err(|e| e.to_string())?;
    let mut latest: HashMap<String, Package> = HashMap::new();
    let mut releases: HashMap<String, usize> = HashMap::new();
    for value in &all {
        let Some(package) = read(value) else { continue };
        *releases.entry(package.name.clone()).or_default() += 1;
        let known = latest.get(&package.name).map(|known| known.version);
        if known.is_none_or(|version| version < package.version) {
            latest.insert(package.name.clone(), package);
        }
    }
    let mut packages: Vec<_> = latest.into_values().collect();
    for package in &mut packages {
        package.releases = releases[&package.name];
    }
    packages.sort_by(|a, b| (Reverse(a.releases), &a.name).cmp(&(Reverse(b.releases), &b.name)));
    Ok(packages)
}

fn read(value: &Value) -> Option<Package> {
    let text = |key: &str| value.get(key)?.as_str().map(str::to_owned);
    let texts = |key: &str| -> Vec<String> {
        let items = value.get(key).and_then(Value::as_array);
        let items = items.into_iter().flatten().filter_map(Value::as_str);
        items.map(str::to_owned).collect()
    };
    let needs = text("compiler").and_then(|version| version.parse::<PackageVersion>().ok());
    if needs.is_some_and(|version| version > PackageVersion::compiler()) {
        return None;
    }
    let (name, description) = (text("name")?, text("description")?);
    let categories = texts("categories");
    let words = [
        vec![description.clone()],
        categories.clone(),
        texts("keywords"),
    ]
    .concat();
    Some(Package {
        version: text("version")?.parse().ok()?,
        authors: texts("authors")
            .iter()
            .map(|author| {
                author
                    .split('<')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            })
            .filter(|author| !author.is_empty())
            .collect(),
        license: text("license").unwrap_or_default(),
        is_template: value.get("template").is_some(),
        words: words.join(" ").to_lowercase(),
        releases: 0,
        name,
        description,
        categories,
    })
}

/// The positions of the packages with all the words of `query`, the best first.
pub fn search(
    packages: &[Package],
    templates: bool,
    category: Option<&str>,
    query: &str,
) -> Vec<usize> {
    let query = query.to_lowercase();
    let whole = query.split_whitespace().collect::<Vec<_>>().join("-");
    let mut found: Vec<(u8, usize)> = packages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.is_template == templates)
        .filter(|(_, p)| category.is_none_or(|c| p.categories.iter().any(|own| own == c)))
        .filter(|(_, p)| {
            let mut words = query.split_whitespace();
            words.all(|word| p.name.contains(word) || p.words.contains(word))
        })
        .map(|(i, p)| {
            let rank = match p.name.as_str() {
                name if name == whole => 0,
                name if name.starts_with(&whole) => 1,
                name if name.contains(&whole) => 2,
                _ => 3,
            };
            (rank, i)
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, i)| i).collect()
}

/// The folder of the package, downloaded if it is not there yet.
pub fn obtain(package: &Package) -> Result<PathBuf, String> {
    let packages = SystemPackages::new(SystemDownloader::new("scrptor"));
    let spec: PackageSpec = package.spec().parse().map_err(|e| format!("{e}"))?;
    let root = packages.obtain(&spec).map_err(|e| e.to_string())?;
    Ok(root.path().to_owned())
}

/// The picture of the first page of a template, small, as a WebP file.
pub fn picture(package: &Package) -> Result<Vec<u8>, String> {
    let Package { name, version, .. } = package;
    get(&format!(
        "{REGISTRY}/thumbnails/{name}-{version}-small.webp"
    ))
}

/// The instructions of a package, from its folder if it was already downloaded.
pub fn instructions(package: &Package) -> Result<Vec<Piece>, String> {
    let Package { name, version, .. } = package;
    let local = [FsPackages::system_data(), FsPackages::system_cache()]
        .into_iter()
        .flatten()
        .map(|folder| {
            folder
                .path()
                .join(format!("preview/{name}/{version}/README.md"))
        })
        .find_map(|path| std::fs::read_to_string(path).ok());
    let text = match local {
        Some(text) => text,
        None => {
            let data = get(&format!("{SOURCES}/{name}/{version}/README.md"))?;
            String::from_utf8_lossy(&data).into_owned()
        }
    };
    Ok(pieces(&text))
}

/// A part of the instructions of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Title(String),
    Text(String),
    /// Code, and whether it is Typst.
    Code(String, bool),
}

/// Divides a Markdown text in what can be shown without a browser.
pub fn pieces(markdown: &str) -> Vec<Piece> {
    let mut found = Vec::new();
    let mut prose = String::new();
    let mut code: Option<(String, &str, String)> = None;
    for line in markdown.lines() {
        let bare = line.trim_start();
        let fence: String = bare.chars().take_while(|c| "`~".contains(*c)).collect();
        match &mut code {
            Some((open, language, text)) => {
                if fence.starts_with(open.as_str()) && bare.trim_end() == fence {
                    let typst = ["typ", "typst"].contains(&language.to_lowercase().as_str());
                    found.push(Piece::Code(text.trim_end().to_owned(), typst));
                    code = None;
                } else {
                    text.push_str(line);
                    text.push('\n');
                }
            }
            None if fence.len() >= 3 => {
                read_prose(&std::mem::take(&mut prose), &mut found);
                let word = |c: char| !c.is_alphanumeric();
                let language = bare[fence.len()..].split(word).find(|w| !w.is_empty());
                code = Some((fence, language.unwrap_or_default(), String::new()));
            }
            None => {
                prose.push_str(line);
                prose.push('\n');
            }
        }
    }
    if let Some((_, _, text)) = code {
        found.push(Piece::Code(text.trim_end().to_owned(), false));
    }
    read_prose(&prose, &mut found);
    found
}

fn read_prose(markdown: &str, found: &mut Vec<Piece>) {
    let text = without_tags(markdown);
    let mut paragraph = String::new();
    let finish = |paragraph: &mut String, found: &mut Vec<Piece>| {
        let text = inline(&std::mem::take(paragraph));
        if text.chars().any(char::is_alphanumeric) {
            found.push(Piece::Text(text));
        }
    };
    for line in text.lines() {
        let bare = line.trim();
        let level = bare.chars().take_while(|c| *c == '#').count();
        let title = (1..=6).contains(&level) && bare[level..].starts_with(' ');
        let item = ["- ", "* ", "+ ", "|", "> "]
            .iter()
            .any(|sign| bare.starts_with(sign))
            || bare
                .split_once(". ")
                .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if bare.starts_with('[') && bare.contains("]: ") {
            // The address of a link.
        } else if bare.is_empty() {
            finish(&mut paragraph, found);
        } else if title {
            finish(&mut paragraph, found);
            let words = inline(bare[level..].trim().trim_end_matches('#').trim());
            if !words.is_empty() {
                found.push(Piece::Title(words));
            }
        } else {
            if !paragraph.is_empty() {
                paragraph.push(if item { '\n' } else { ' ' });
            }
            let words = match bare.strip_prefix("- ").or(bare.strip_prefix("* ")) {
                Some(rest) => format!("• {rest}"),
                None => bare.to_owned(),
            };
            paragraph.push_str(&words);
        }
    }
    finish(&mut paragraph, found);
}

/// Takes the HTML out, but not what only looks like it, such as `<string>`.
fn without_tags(text: &str) -> String {
    const TAGS: &[&str] = &[
        "a",
        "b",
        "blockquote",
        "br",
        "center",
        "code",
        "dd",
        "details",
        "div",
        "dl",
        "dt",
        "em",
        "figure",
        "h1",
        "h2",
        "h3",
        "h4",
        "hr",
        "i",
        "img",
        "kbd",
        "li",
        "ol",
        "p",
        "picture",
        "small",
        "source",
        "span",
        "strong",
        "sub",
        "summary",
        "sup",
        "tbody",
        "table",
        "td",
        "tr",
        "ul",
    ];
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let name = rest[1..].trim_start_matches('/');
        let name = &name[..name
            .find(|c: char| !c.is_alphanumeric())
            .unwrap_or(name.len())];
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|end| end + 3)
        } else if TAGS.contains(&name.to_lowercase().as_str()) {
            rest.find('>').map(|end| end + 1)
        } else {
            None
        };
        match end {
            Some(end) => rest = &rest[end..],
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// Links become their words, pictures go away, and so do the signs of bold and code.
fn inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let picture = rest[..start].ends_with('!');
        out.push_str(&rest[..start - usize::from(picture)]);
        let mut depth = 0;
        let close = rest[start..].char_indices().find(|(_, c)| {
            depth += i32::from(*c == '[') - i32::from(*c == ']');
            depth == 0
        });
        let Some(close) = close.map(|(i, _)| start + i) else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let words = &rest[start + 1..close];
        rest = &rest[close + 1..];
        let target = rest.starts_with('(').then(|| rest.find(')')).flatten();
        match target {
            Some(end) => {
                rest = &rest[end + 1..];
                if !picture {
                    out.push_str(&inline(words));
                }
            }
            // `[words][name]`, with the address somewhere else.
            None if rest.starts_with('[') && rest.contains(']') => {
                rest = &rest[rest.find(']').map_or(0, |end| end + 1)..];
                if !picture {
                    out.push_str(&inline(words));
                }
            }
            None => out.push_str(&format!("[{words}]")),
        }
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace('`', "");
    // A `_` is a sign of Markdown only outside of the words.
    let mut plain = String::new();
    let mut left = ' ';
    let mut signs = out.chars().peekable();
    while let Some(c) = signs.next() {
        let next = signs.peek().copied().unwrap_or(' ');
        if c != '_' || (left.is_alphanumeric() && next.is_alphanumeric()) {
            plain.push(c);
        }
        left = c;
    }
    plain.trim().to_owned()
}

/// An example ready for a document that already has its own settings: the lines that
/// import the package, at the version of `package`, and the rest.
pub fn example(package: &Package, code: &str) -> (Vec<String>, String) {
    let mut imports = Vec::new();
    let mut rest = Vec::new();
    let start = format!("#import \"@preview/{}:", package.name);
    for line in code.lines() {
        if let Some(tail) = line.trim().strip_prefix(&start) {
            let tail = tail.split_once('"').map_or("", |(_, tail)| tail);
            imports.push(format!("#import \"{}\"{tail}", package.spec()));
        } else if !line.starts_with("#set page(") || !line.trim_end().ends_with(')') {
            rest.push(line);
        }
    }
    (imports, rest.join("\n").trim().to_owned())
}

/// The line that imports the package as its author does in the instructions.
pub fn import(package: &Package, instructions: &[Piece]) -> String {
    let complete = |line: &String| {
        let (open, close) = (line.matches('(').count(), line.matches(')').count());
        open == close && !line.trim_end().ends_with([':', ','])
    };
    instructions
        .iter()
        .filter_map(|piece| match piece {
            Piece::Code(code, true) => Some(example(package, code).0),
            _ => None,
        })
        .flatten()
        .find(complete)
        .unwrap_or_else(|| package.import())
}
