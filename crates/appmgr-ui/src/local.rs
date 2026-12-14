//! Local package files and hub search: what the Install App view needs to
//! inspect a file before installing it.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use appmgr_core::appimage::{LocalAppImageInstall, inspect_local_appimage};
use appmgr_core::github::system_arch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalKind {
    Deb,
    AppImage,
    Flatpak,
    FlatpakRef,
    Archive,
}

impl LocalKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Deb => "DEB",
            Self::AppImage => "AppImage",
            Self::Flatpak => "Flatpak",
            Self::FlatpakRef => "Flatpak ref",
            Self::Archive => "Archive",
        }
    }

    pub fn installable(self) -> bool {
        !matches!(self, Self::Archive)
    }
}

pub fn kind_for(path: &Path) -> Option<LocalKind> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name.ends_with(".appimage") {
        Some(LocalKind::AppImage)
    } else if name.ends_with(".deb") {
        Some(LocalKind::Deb)
    } else if name.ends_with(".flatpakref") {
        Some(LocalKind::FlatpakRef)
    } else if name.ends_with(".flatpak") {
        Some(LocalKind::Flatpak)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") || name.ends_with(".tar.xz") {
        Some(LocalKind::Archive)
    } else {
        None
    }
}

/// Everything the pre-install card shows for a file on disk.
#[derive(Debug, Clone)]
pub struct LocalPlan {
    pub path: PathBuf,
    pub name: String,
    pub version: Option<String>,
    pub arch: String,
    pub size: u64,
    pub kind: LocalKind,
    pub description: Option<String>,
    /// The inspected AppImage plan, ready to commit once confirmed.
    pub appimage: Option<LocalAppImageInstall>,
}

impl LocalPlan {
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// Inspects a local file without installing it.
pub fn inspect(path: &Path) -> Result<LocalPlan, String> {
    let kind = kind_for(path).ok_or_else(|| "Unsupported file type.".to_owned())?;
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let size = metadata.len();
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Package".to_owned());

    match kind {
        LocalKind::AppImage => {
            let plan = inspect_local_appimage(path)?;
            Ok(LocalPlan {
                path: path.to_path_buf(),
                name: plan.name.clone(),
                version: appmgr_core::version::version_from_filename(path),
                arch: std::env::consts::ARCH.to_owned(),
                size,
                kind,
                description: plan.desktop.comment.clone(),
                appimage: Some(plan),
            })
        }
        LocalKind::Deb => {
            let package = deb_field(path, "Package")?.unwrap_or_else(|| stem.clone());
            let version = deb_field(path, "Version")?;
            let arch = deb_field(path, "Architecture")?.unwrap_or_else(|| "unknown".to_owned());
            let description = deb_field(path, "Description")?;
            Ok(LocalPlan {
                path: path.to_path_buf(),
                name: package,
                version,
                arch,
                size,
                kind,
                description,
                appimage: None,
            })
        }
        LocalKind::Flatpak | LocalKind::FlatpakRef => Ok(LocalPlan {
            path: path.to_path_buf(),
            name: stem,
            version: None,
            arch: system_arch().to_owned(),
            size,
            kind,
            description: None,
            appimage: None,
        }),
        LocalKind::Archive => Ok(LocalPlan {
            path: path.to_path_buf(),
            name: stem,
            version: None,
            arch: system_arch().to_owned(),
            size,
            kind,
            description: Some("Archives cannot be installed directly.".to_owned()),
            appimage: None,
        }),
    }
}

fn deb_field(path: &Path, field: &str) -> Result<Option<String>, String> {
    let output = std::process::Command::new("dpkg-deb")
        .args(["-f", &path.to_string_lossy(), field])
        .output()
        .map_err(|error| format!("could not run dpkg-deb: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            "dpkg-deb could not read this package.".to_owned()
        } else {
            stderr
        });
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let value = text
        .lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned);
    Ok(value)
}

/// Files already waiting in ~/Downloads that App Manager can install.
pub fn recent_downloads() -> Vec<PathBuf> {
    let mut dir = std::env::var_os("XDG_DOWNLOAD_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads")));
    let Some(downloads) = dir.take() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&downloads) else {
        return Vec::new();
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() || kind_for(&path).is_none() {
                return None;
            }
            let modified = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some((modified, path))
        })
        .collect();
    files.sort_by(|left, right| right.0.cmp(&left.0));
    files.into_iter().take(6).map(|(_, path)| path).collect()
}

pub async fn choose_file() -> Result<Option<PathBuf>, String> {
    use cosmic::dialog::file_chooser::{self, FileFilter, open};
    let filter = FileFilter::new("Installable packages")
        .glob("*.deb")
        .glob("*.AppImage")
        .glob("*.appimage")
        .glob("*.flatpak")
        .glob("*.flatpakref")
        .glob("*.tar.gz")
        .glob("*.tgz")
        .glob("*.tar.xz");
    let dialog = open::Dialog::new()
        .title("Choose a package or AppImage")
        .filter(filter);
    match dialog.open_file().await {
        Ok(response) => response
            .url()
            .to_file_path()
            .map(Some)
            .map_err(|()| "the selected file is not a local path".to_owned()),
        Err(file_chooser::Error::Cancelled) => Ok(None),
        Err(error) => Err(format!("could not open the file chooser: {error}")),
    }
}

#[derive(Debug, Clone)]
pub struct HubResult {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: Option<String>,
    pub source: HubSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubSource {
    Apt,
    Flathub,
}

impl HubSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Apt => "APT",
            Self::Flathub => "Flathub",
        }
    }
}

/// Searches apt and Flathub at the same time. A failure in one does not hide
/// results from the other.
pub fn hub_search(query: &str) -> Result<Vec<HubResult>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut results = Vec::new();

    if let Ok(output) = std::process::Command::new("apt-cache")
        .args(["search", "--names-only", query])
        .output()
        && output.status.success()
    {
        for line in String::from_utf8_lossy(&output.stdout).lines().take(14) {
            let Some((package, description)) = line.split_once(" - ") else {
                continue;
            };
            results.push(HubResult {
                id: package.trim().to_owned(),
                name: package.trim().to_owned(),
                description: description.trim().to_owned(),
                version: None,
                source: HubSource::Apt,
            });
        }
    }

    if let Ok(output) = std::process::Command::new("flatpak")
        .args([
            "search",
            "--columns=application,name,description,version,remotes",
            query,
        ])
        .output()
        && output.status.success()
    {
        for line in String::from_utf8_lossy(&output.stdout).lines().take(10) {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 3 || fields[0].trim().is_empty() {
                continue;
            }
            results.push(HubResult {
                id: fields[0].trim().to_owned(),
                name: fields[1].trim().to_owned(),
                description: fields[2].trim().to_owned(),
                version: fields
                    .get(3)
                    .map(|value| value.trim())
                    .filter(|value| !value.is_empty() && *value != "-")
                    .map(str::to_owned),
                source: HubSource::Flathub,
            });
        }
    }

    if results.is_empty() {
        Err(format!("No packages found for “{query}”."))
    } else {
        Ok(results)
    }
}
