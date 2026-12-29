//! Templates for new documents: the ones of the program and those of Typst Universe.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use typst::syntax::package::{PackageSpec, VersionlessPackageSpec};
use typst_kit::downloader::SystemDownloader;
use typst_kit::packages::{SystemPackages, UniversePackages};

/// The templates of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    Letter,
    Report,
    Article,
}

impl Template {
    pub const ALL: [Self; 3] = [Self::Letter, Self::Report, Self::Article];

    /// The text of the template, in English if it is not there in `language`.
    pub fn text(self, language: &str) -> &'static str {
        macro_rules! template {
            ($language:literal, $name:literal) => {
                include_str!(concat!("../templates/", $language, "/", $name, ".typ"))
            };
        }
        match (self, language) {
            (Self::Letter, "it") => template!("it", "letter"),
            (Self::Report, "it") => template!("it", "report"),
            (Self::Article, "it") => template!("it", "article"),
            (Self::Letter, _) => template!("en", "letter"),
            (Self::Report, _) => template!("en", "report"),
            (Self::Article, _) => template!("en", "article"),
        }
    }
}

/// Starts a project from a template of Typst Universe, given as `name`, `name:1.0.0`
/// or `@preview/name`, in a new folder inside `folder`. Returns the file to open.
///
/// Downloads the package if it is not there yet.
pub fn from_universe(name: &str, folder: &Path) -> Result<PathBuf, String> {
    let name = name.trim().trim_start_matches("@preview/");
    let full = format!("@{}/{name}", UniversePackages::NAMESPACE);
    let packages = SystemPackages::new(SystemDownloader::new("scrptor"));
    let spec: PackageSpec = if name.contains(':') {
        full.parse().map_err(|e| format!("{e}"))?
    } else {
        let spec: VersionlessPackageSpec = full.parse().map_err(|e| format!("{e}"))?;
        let version = packages.latest_version(&spec).map_err(|e| e.to_string())?;
        spec.at(version)
    };
    let root = packages.obtain(&spec).map_err(|e| e.to_string())?;
    start(root.path(), folder, &spec.name)
}

/// Copies the template in the package at `package` to a new folder of `folder`.
pub fn start(package: &Path, folder: &Path, name: &str) -> Result<PathBuf, String> {
    let manifest = fs::read_to_string(package.join("typst.toml")).map_err(|e| e.to_string())?;
    let manifest: toml::Table = manifest
        .parse()
        .map_err(|e: toml::de::Error| e.to_string())?;
    let field = |key: &str| {
        let value = manifest.get("template")?.get(key)?.as_str()?;
        // Nothing outside of the package.
        let inside = |c| matches!(c, Component::Normal(_) | Component::CurDir);
        Path::new(value).components().all(inside).then_some(value)
    };
    let (Some(source), Some(entry)) = (field("path"), field("entrypoint")) else {
        return Err(format!("{name}: no template"));
    };
    let target = (1..)
        .map(|n| match n {
            1 => folder.join(name),
            _ => folder.join(format!("{name}-{n}")),
        })
        .find(|path| !path.exists())
        .expect("there is always another number");
    copy(&package.join(source), &target).map_err(|e| e.to_string())?;
    Ok(target.join(entry))
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy(&entry.path(), &target)?;
        } else if kind.is_file() {
            // Not `fs::copy`: packages can be read-only.
            fs::write(target, fs::read(entry.path())?)?;
        }
    }
    Ok(())
}
