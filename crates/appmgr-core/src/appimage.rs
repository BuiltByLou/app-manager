//! Local AppImage installs: read the desktop entry and icon an AppImage
//! carries, then integrate it for the current user.

use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundledDesktop {
    pub name: String,
    pub comment: Option<String>,
    pub categories: Option<String>,
    pub keywords: Option<String>,
    pub startup_wm_class: Option<String>,
    pub terminal: bool,
    pub no_display: bool,
    pub icon: Option<String>,
    /// Arguments of the bundled `Exec`, without the program and field codes.
    pub exec_args: Vec<String>,
}

pub fn parse_bundled_desktop(text: &str) -> Option<BundledDesktop> {
    let mut in_entry = false;
    let mut name = String::new();
    let mut comment = None;
    let mut categories = None;
    let mut keywords = None;
    let mut startup_wm_class = None;
    let mut terminal = false;
    let mut no_display = false;
    let mut hidden = false;
    let mut icon = None;
    let mut exec = None;
    let mut kind = None;

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_entry = section == "Desktop Entry";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => name = value.to_owned(),
            "Comment" => comment = non_empty(value),
            "Categories" => categories = non_empty(value),
            "Keywords" => keywords = non_empty(value),
            "StartupWMClass" => startup_wm_class = non_empty(value),
            "Terminal" => terminal = value.eq_ignore_ascii_case("true"),
            "NoDisplay" => no_display = value.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = value.eq_ignore_ascii_case("true"),
            "Icon" => icon = non_empty(value),
            "Exec" => exec = Some(value),
            "Type" => kind = Some(value),
            _ => {}
        }
    }

    if hidden {
        return None;
    }
    if kind.is_some_and(|kind| kind != "Application") {
        return None;
    }

    Some(BundledDesktop {
        name,
        comment,
        categories,
        keywords,
        startup_wm_class,
        terminal,
        no_display,
        icon,
        exec_args: exec_arguments(exec?),
    })
}

fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

/// Splits an `Exec` value into arguments. Double quotes group whitespace, and
/// a backslash escapes the next character.
fn split_exec_tokens(exec: &str) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = exec.chars();

    while let Some(character) = chars.next() {
        if quoted {
            match character {
                '"' => quoted = false,
                '\\' => {
                    let escaped = chars.next()?;
                    if matches!(escaped, '"' | '`' | '$' | '\\') {
                        current.push(escaped);
                    } else {
                        current.push('\\');
                        current.push(escaped);
                    }
                }
                _ => current.push(character),
            }
        } else {
            match character {
                '"' => {
                    quoted = true;
                    started = true;
                }
                '\\' => {
                    current.push(chars.next()?);
                    started = true;
                }
                character if character.is_whitespace() => {
                    if started || !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                        started = false;
                    }
                }
                _ => {
                    current.push(character);
                    started = true;
                }
            }
        }
    }

    if quoted {
        return None;
    }
    if started || !current.is_empty() {
        tokens.push(current);
    }
    Some(tokens)
}

fn exec_arguments(exec: &str) -> Vec<String> {
    let Some(tokens) = split_exec_tokens(exec) else {
        return Vec::new();
    };
    let mut index = 0;

    if tokens
        .first()
        .is_some_and(|token| token == "env" || token.ends_with("/env"))
    {
        index += 1;
        while index < tokens.len() {
            let token = &tokens[index];
            if token == "--" {
                index += 1;
                break;
            }
            if token.starts_with('-') || is_env_assignment(token) {
                index += 1;
                continue;
            }
            break;
        }
    }

    // The first remaining token is the program itself; the installed image
    // replaces it.
    if index < tokens.len() {
        index += 1;
    }

    tokens[index..]
        .iter()
        .filter(|token| !token.starts_with('%'))
        .cloned()
        .collect()
}

fn is_env_assignment(token: &str) -> bool {
    token
        .split_once('=')
        .is_some_and(|(name, _)| !name.is_empty() && !name.contains('/'))
}

fn quote_exec_arg(arg: &str) -> String {
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('"');
    for character in arg.chars() {
        if matches!(character, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

pub fn render_desktop_entry(
    desktop: &BundledDesktop,
    installed_image: &Path,
    icon_name: &str,
) -> String {
    let mut entry = String::from("[Desktop Entry]\nType=Application\n");
    entry.push_str(&format!("Name={}\n", desktop.name));
    if let Some(comment) = &desktop.comment {
        entry.push_str(&format!("Comment={comment}\n"));
    }

    let mut exec = quote_exec_arg(&installed_image.to_string_lossy());
    for argument in &desktop.exec_args {
        exec.push(' ');
        exec.push_str(&quote_exec_arg(argument));
    }
    entry.push_str(&format!("Exec={exec}\n"));
    entry.push_str(&format!("Icon={icon_name}\n"));

    let categories = desktop
        .categories
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("Utility;");
    entry.push_str(&format!("Categories={}\n", with_semicolon(categories)));

    if let Some(keywords) = &desktop.keywords {
        entry.push_str(&format!("Keywords={}\n", with_semicolon(keywords)));
    }
    if let Some(class) = &desktop.startup_wm_class {
        entry.push_str(&format!("StartupWMClass={class}\n"));
    }
    entry.push_str(&format!("Terminal={}\n", desktop.terminal));
    if desktop.no_display {
        entry.push_str("NoDisplay=true\n");
    }

    entry
}

fn with_semicolon(value: &str) -> String {
    if value.ends_with(';') {
        value.to_owned()
    } else {
        format!("{value};")
    }
}

#[derive(Debug)]
struct Staging {
    dir: PathBuf,
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Debug, Clone)]
pub struct LocalAppImageInstall {
    pub name: String,
    pub target: PathBuf,
    pub desktop: BundledDesktop,
    pub icon_source: Option<PathBuf>,
    pub source: PathBuf,
    pub staged_image: PathBuf,
    staging: Arc<Staging>,
}

impl LocalAppImageInstall {
    /// The staging directory is kept alive by an `Arc`, so cloning the plan
    /// (as the UI message does) never removes it while another copy uses it.
    pub fn staging_dir(&self) -> &Path {
        &self.staging.dir
    }
}

pub fn inspect_local_appimage(source: &Path) -> Result<LocalAppImageInstall, String> {
    inspect_local_appimage_in(source, &home_dir())
}

fn inspect_local_appimage_in(
    source: &Path,
    home: &Path,
) -> Result<LocalAppImageInstall, String> {
    let cache = home.join(".cache/app-manager/downloads");
    let mut plan = prepare_appimage_in(source, &cache)?;
    plan.target = stable_local_target(home, &plan.name);
    Ok(plan)
}

/// Used by the GitHub flow, which already knows the destination path.
pub(crate) fn inspect_appimage_into(
    source: &Path,
    target: &Path,
) -> Result<LocalAppImageInstall, String> {
    inspect_appimage_into_in(source, target, &home_dir())
}

fn inspect_appimage_into_in(
    source: &Path,
    target: &Path,
    home: &Path,
) -> Result<LocalAppImageInstall, String> {
    let cache = home.join(".cache/app-manager/downloads");
    let mut plan = prepare_appimage_in(source, &cache)?;
    plan.target = target.to_path_buf();
    Ok(plan)
}

fn prepare_appimage_in(
    source: &Path,
    cache: &Path,
) -> Result<LocalAppImageInstall, String> {
    let metadata = std::fs::metadata(source)
        .map_err(|error| format!("could not read {}: {error}", source.display()))?;
    if !metadata.is_file() {
        return Err(format!("{} is not a file", source.display()));
    }
    let is_appimage = source
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("appimage"));
    if !is_appimage {
        return Err(format!("{} is not an AppImage file", source.display()));
    }

    sweep_stale_staging_in(cache);
    std::fs::create_dir_all(cache)
        .map_err(|error| format!("could not create {}: {error}", cache.display()))?;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let dir = cache.join(format!("staging-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    let staging = Arc::new(Staging { dir: dir.clone() });
    let staged_image = dir.join("payload.AppImage");

    std::fs::copy(source, &staged_image)
        .map_err(|error| format!("could not copy {}: {error}", source.display()))?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&staged_image, std::fs::Permissions::from_mode(0o755))
        .map_err(|error| format!("could not make {} executable: {error}", staged_image.display()))?;

    let output = run_appimage_extract(&staged_image, &dir)
        .map_err(|error| format!("could not run {}: {error}", staged_image.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let last = stderr.lines().rev().find(|line| !line.trim().is_empty());
        let detail = last.map(str::trim).unwrap_or("no error output");
        return Err(format!(
            "could not extract {}: {detail}",
            source.display()
        ));
    }

    let root = dir.join("squashfs-root");
    if !root.is_dir() {
        return Err(format!(
            "{} did not create a squashfs-root directory",
            source.display()
        ));
    }

    let stem = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let desktop = find_bundled_desktop(&root)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| parse_bundled_desktop(&text))
        .unwrap_or_else(|| fallback_desktop(&stem));
    let mut desktop = desktop;
    if desktop.name.trim().is_empty() {
        desktop.name = stem;
    }
    let name = desktop.name.clone();
    let icon_source = find_bundled_icon(&root, &desktop).filter(|path| icon_extension(path).is_some());

    Ok(LocalAppImageInstall {
        name,
        target: PathBuf::new(),
        desktop,
        icon_source,
        source: source.to_path_buf(),
        staged_image,
        staging,
    })
}

pub fn commit_local_appimage(plan: LocalAppImageInstall) -> Result<PathBuf, String> {
    commit_local_appimage_in(&plan, &home_dir())
}

fn commit_local_appimage_in(plan: &LocalAppImageInstall, home: &Path) -> Result<PathBuf, String> {
    let target = &plan.target;
    let source = std::fs::canonicalize(&plan.source)
        .map_err(|error| format!("could not resolve {}: {error}", plan.source.display()))?;
    if source == canonical_target_path(target) {
        return Err("already installed in ~/Applications".to_owned());
    }

    let stem = target
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| format!("{} has no file name", target.display()))?;

    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    let part = match target.parent() {
        Some(parent) => parent.join(format!("{stem}.part")),
        None => target.with_file_name(format!("{stem}.part")),
    };
    let install = (|| -> Result<(), String> {
        std::fs::copy(&plan.staged_image, &part).map_err(|error| {
            format!("could not copy the AppImage to {}: {error}", part.display())
        })?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("could not make the AppImage executable: {error}"))?;
        std::fs::rename(&part, target)
            .map_err(|error| format!("could not move the AppImage into {}: {error}", target.display()))?;
        Ok(())
    })();
    if let Err(error) = install {
        let _ = std::fs::remove_file(&part);
        return Err(error);
    }

    let icons_dir = home.join(".local/share/icons");
    let desktop_dir = home.join(".local/share/applications");
    std::fs::create_dir_all(&icons_dir)
        .map_err(|error| format!("could not create {}: {error}", icons_dir.display()))?;
    std::fs::create_dir_all(&desktop_dir)
        .map_err(|error| format!("could not create {}: {error}", desktop_dir.display()))?;

    for extension in ["png", "svg", "xpm"] {
        let _ = std::fs::remove_file(icons_dir.join(format!("{stem}.{extension}")));
    }
    let mut icon_name = desktop_icon_name(plan.desktop.icon.as_deref())
        .unwrap_or("application-x-executable")
        .to_owned();
    if let Some(icon_source) = &plan.icon_source
        && let Some(extension) = icon_extension(icon_source)
        && std::fs::copy(icon_source, icons_dir.join(format!("{stem}.{extension}"))).is_ok()
    {
        icon_name = stem.clone();
    }

    let content = render_desktop_entry(&plan.desktop, target, &icon_name);
    let desktop_path = desktop_dir.join(format!("{stem}.desktop"));
    let tmp = desktop_dir.join(format!("{stem}.desktop.tmp"));
    let write = (|| -> Result<(), String> {
        std::fs::write(&tmp, content)
            .map_err(|error| format!("could not write {}: {error}", tmp.display()))?;
        std::fs::rename(&tmp, &desktop_path).map_err(|error| {
            format!("could not move the desktop entry to {}: {error}", desktop_path.display())
        })?;
        Ok(())
    })();
    if let Err(error) = write {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }

    let _ = std::process::Command::new("update-desktop-database")
        .arg(&desktop_dir)
        .output();
    let _ = std::process::Command::new("gtk-update-icon-cache")
        .args(["-q", "-t", "-f"])
        .arg(&icons_dir)
        .output();
    Ok(target.clone())
}

fn canonical_target_path(target: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(target) {
        return real;
    }
    if let (Some(parent), Some(name)) = (target.parent(), target.file_name())
        && let Ok(real_parent) = std::fs::canonicalize(parent)
    {
        return real_parent.join(name);
    }
    std::path::absolute(target).unwrap_or_else(|_| target.to_path_buf())
}

fn desktop_icon_name(icon: Option<&str>) -> Option<&str> {
    let icon = icon?.trim();
    if icon.is_empty()
        || !icon
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'))
    {
        return None;
    }
    Some(icon)
}

fn run_appimage_extract(
    image: &Path,
    dir: &Path,
) -> std::io::Result<std::process::Output> {
    // On Linux, a concurrent fork in another thread can briefly inherit the
    // write descriptor of a freshly copied script and make exec return
    // ETXTBSY. Retry that transient error instead of failing the inspection.
    for attempt in 0..5 {
        match std::process::Command::new(image)
            .arg("--appimage-extract")
            .current_dir(dir)
            .output()
        {
            Err(error) if error.raw_os_error() == Some(26) && attempt < 4 => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            result => return result,
        }
    }
    unreachable!("the retry loop always returns on the last attempt")
}

fn fallback_desktop(stem: &str) -> BundledDesktop {
    BundledDesktop {
        name: stem.to_owned(),
        comment: None,
        categories: None,
        keywords: None,
        startup_wm_class: None,
        terminal: false,
        no_display: false,
        icon: None,
        exec_args: Vec::new(),
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn sweep_stale_staging_in(cache: &Path) {
    let Ok(entries) = std::fs::read_dir(cache) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("staging-") {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn find_bundled_desktop(root: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for dir in [root.to_path_buf(), root.join("usr/share/applications")] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("desktop") {
                candidates.push(path);
            }
        }
    }
    candidates.sort();

    let mut best: Option<(u8, PathBuf)> = None;
    for path in candidates {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Some(desktop) = parse_bundled_desktop(&text) else {
            continue;
        };
        let score = u8::from(!text.contains("X-AppImage-")) * 2 + u8::from(desktop.no_display);
        if best.as_ref().is_none_or(|(best_score, _)| score < *best_score) {
            best = Some((score, path));
        }
    }
    best.map(|(_, path)| path)
}

fn find_bundled_icon(root: &Path, desktop: &BundledDesktop) -> Option<PathBuf> {
    let dir_icon = root.join(".DirIcon");
    if dir_icon.is_file() {
        return Some(dir_icon);
    }

    for dir in [root.join("usr/share/icons"), root.join("usr/share/pixmaps")] {
        if let Some(path) = largest_icon(&dir) {
            return Some(path);
        }
    }

    let wanted = desktop.icon.as_deref()?;
    let wanted = Path::new(wanted)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if wanted.is_empty() {
        return None;
    }
    for dir in [root.join("usr/share/icons"), root.join("usr/share/pixmaps")] {
        if let Some(path) = find_icon_named(&dir, &wanted) {
            return Some(path);
        }
    }
    None
}

fn largest_icon(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    collect_largest_icon(dir, &mut best);
    best.map(|(_, path)| path)
}

fn collect_largest_icon(dir: &Path, best: &mut Option<(u64, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_largest_icon(&path, best);
        } else if icon_extension(&path).is_some() {
            let size = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            if best.as_ref().is_none_or(|(best_size, _)| size > *best_size) {
                *best = Some((size, path));
            }
        }
    }
}

fn find_icon_named(dir: &Path, wanted: &str) -> Option<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return None;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_icon_named(&path, wanted) {
                return Some(found);
            }
        } else {
            let name = path.file_name().map(|name| name.to_string_lossy());
            let stem = path.file_stem().map(|stem| stem.to_string_lossy());
            if name.as_deref() == Some(wanted) || stem.as_deref() == Some(wanted) {
                return Some(path);
            }
        }
    }
    None
}

fn icon_extension(path: &Path) -> Option<&'static str> {
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        let extension = extension.to_ascii_lowercase();
        match extension.as_str() {
            "png" => return Some("png"),
            "svg" => return Some("svg"),
            "xpm" => return Some("xpm"),
            _ => {}
        }
    }

    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"/* XPM */") {
        Some("xpm")
    } else {
        let start = bytes
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .map(|index| &bytes[index..])
            .unwrap_or(&[]);
        if start.starts_with(b"<svg") || start.starts_with(b"<?xml") {
            Some("svg")
        } else {
            None
        }
    }
}

pub fn sanitize_app_name(input: &str) -> Option<String> {
    let mut name = String::new();
    let mut separator = false;
    for character in input.chars() {
        let safe = character.is_alphanumeric() || matches!(character, '-' | '_' | '.');
        if safe {
            name.push(character);
            separator = false;
        } else if !separator && !name.is_empty() {
            name.push('-');
            separator = true;
        }
    }

    let name: String = name
        .trim_matches(|character| character == '-' || character == '.')
        .chars()
        .take(80)
        .collect();
    let name = name
        .trim_matches(|character| character == '-' || character == '.')
        .to_owned();
    if name.is_empty() || name == "." || name == ".." {
        None
    } else {
        Some(name)
    }
}

fn stable_local_target(home: &Path, display_name: &str) -> PathBuf {
    let name = sanitize_app_name(display_name).unwrap_or_else(|| "app".to_owned());
    home.join("Applications").join(format!("{name}.AppImage"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMBEDDED: &str = "\
[Desktop Entry]
Type=Application
Name=Aplicação Fixe
Comment=Edita imagens
Categories=Utility;Graphics;
Keywords=image;editor;
StartupWMClass=app-fixe
Terminal=true
Icon=app-fixe
Exec=/tmp/AppRun \"duas palavras\" %U
";

    #[test]
    fn parses_the_fields_an_appimage_carries() {
        let desktop = parse_bundled_desktop(EMBEDDED).expect("entrada válida");

        assert_eq!(desktop.name, "Aplicação Fixe");
        assert_eq!(desktop.comment.as_deref(), Some("Edita imagens"));
        assert_eq!(desktop.categories.as_deref(), Some("Utility;Graphics;"));
        assert_eq!(desktop.keywords.as_deref(), Some("image;editor;"));
        assert_eq!(desktop.startup_wm_class.as_deref(), Some("app-fixe"));
        assert!(desktop.terminal);
        assert!(!desktop.no_display);
        assert_eq!(desktop.icon.as_deref(), Some("app-fixe"));
        assert_eq!(desktop.exec_args, ["duas palavras"]);
    }

    #[test]
    fn drops_env_assignments_and_field_codes_from_exec() {
        let text = "\
[Desktop Entry]
Type=Application
Name=App
Exec=env FOO=1 /path/AppRun --no-sandbox %F
";
        let desktop = parse_bundled_desktop(text).expect("entrada válida");

        assert_eq!(desktop.exec_args, ["--no-sandbox"]);
    }

    #[test]
    fn drops_standalone_field_codes() {
        let text = "\
[Desktop Entry]
Type=Application
Name=App
Exec=/path/AppRun %f %U %%
";
        let desktop = parse_bundled_desktop(text).expect("entrada válida");

        assert!(desktop.exec_args.is_empty());
    }

    #[test]
    fn renders_a_quoted_exec_and_keeps_optional_fields() {
        let desktop = BundledDesktop {
            name: "Aplicação Fixe".to_owned(),
            comment: Some("Edita imagens".to_owned()),
            categories: None,
            keywords: Some("image;editor".to_owned()),
            startup_wm_class: Some("app-fixe".to_owned()),
            terminal: false,
            no_display: false,
            icon: Some("app-fixe".to_owned()),
            exec_args: vec![
                "--flag".to_owned(),
                "a\"b".to_owned(),
                "x$y".to_owned(),
                "t`q".to_owned(),
                "p\\q".to_owned(),
            ],
        };
        let image = Path::new("/home/u/Applications/Aplicação Fixe.AppImage");

        let entry = render_desktop_entry(&desktop, image, "Aplicação Fixe");

        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("Type=Application\n"));
        assert!(entry.contains("Name=Aplicação Fixe\n"));
        assert!(entry.contains("Comment=Edita imagens\n"));
        assert!(entry.contains("Categories=Utility;\n"));
        assert!(entry.contains("Keywords=image;editor;\n"));
        assert!(entry.contains("StartupWMClass=app-fixe\n"));
        assert!(entry.contains("Terminal=false\n"));
        assert!(entry.contains("Icon=Aplicação Fixe\n"));
        assert!(entry.contains(
            "Exec=\"/home/u/Applications/Aplicação Fixe.AppImage\" \"--flag\" \"a\\\"b\" \"x\\$y\" \"t\\`q\" \"p\\\\q\"\n"
        ));
        assert!(!entry.contains("TryExec"));
        assert!(!entry.contains("DBusActivatable"));
        assert!(!entry.contains("Actions"));
        assert!(!entry.contains("NoDisplay"));
    }

    #[test]
    fn quotes_each_exec_argument() {
        assert_eq!(quote_exec_arg("plain"), "\"plain\"");
        assert_eq!(quote_exec_arg("a b"), "\"a b\"");
    }
}

#[cfg(test)]
mod preparation_tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "appmgr-appimage-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn desktop(name: &str, extra: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=/tmp/AppRun\n{extra}"
        )
    }

    #[test]
    fn finds_the_root_desktop_entry_first() {
        let root = temp_dir("desktop-root");
        let usr = root.join("usr/share/applications");
        fs::create_dir_all(&usr).unwrap();
        fs::write(root.join("root.desktop"), desktop("Root", "")).unwrap();
        fs::write(usr.join("usr.desktop"), desktop("Usr", "")).unwrap();

        assert_eq!(
            find_bundled_desktop(&root),
            Some(root.join("root.desktop"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn falls_back_to_usr_share_applications() {
        let root = temp_dir("desktop-usr");
        let usr = root.join("usr/share/applications");
        fs::create_dir_all(&usr).unwrap();
        fs::write(usr.join("usr.desktop"), desktop("Usr", "")).unwrap();

        assert_eq!(
            find_bundled_desktop(&root),
            Some(usr.join("usr.desktop"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn prefers_x_appimage_metadata_then_visible_then_alphabetical() {
        let root = temp_dir("desktop-choice");
        fs::write(root.join("a.desktop"), desktop("Plain", "NoDisplay=true\n")).unwrap();
        fs::write(
            root.join("b.desktop"),
            desktop("Tagged", "X-AppImage-Version=1.2.3\n"),
        )
        .unwrap();
        assert_eq!(
            find_bundled_desktop(&root),
            Some(root.join("b.desktop"))
        );

        fs::remove_file(root.join("b.desktop")).unwrap();
        fs::write(root.join("b.desktop"), desktop("Visible", "")).unwrap();
        assert_eq!(
            find_bundled_desktop(&root),
            Some(root.join("b.desktop"))
        );

        fs::write(root.join("0.desktop"), desktop("First", "")).unwrap();
        assert_eq!(
            find_bundled_desktop(&root),
            Some(root.join("0.desktop"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sanitizes_names_without_leaving_the_applications_directory() {
        assert_eq!(sanitize_app_name("Aplicação Fixe"), Some("Aplicação-Fixe".to_owned()));
        assert_eq!(sanitize_app_name("a/b\\c"), Some("a-b-c".to_owned()));
        assert_eq!(sanitize_app_name("   "), None);
        assert_eq!(sanitize_app_name("/"), None);
        assert_eq!(sanitize_app_name(".."), None);
        assert_eq!(sanitize_app_name("a\u{0}b"), Some("a-b".to_owned()));
    }

    #[test]
    fn derives_the_target_from_the_display_name() {
        let home = Path::new("/home/test");

        assert_eq!(
            stable_local_target(home, "Aplicação Fixe"),
            Path::new("/home/test/Applications/Aplicação-Fixe.AppImage")
        );
        assert_eq!(
            stable_local_target(home, ".."),
            Path::new("/home/test/Applications/app.AppImage")
        );
    }

    #[test]
    fn inspects_a_prepared_appimage_without_touching_the_profile() {
        let dir = temp_dir("inspect");
        let fixture = dir.join("fixture");
        fs::create_dir_all(&fixture).unwrap();
        fs::write(fixture.join("app.desktop"), desktop("Aplicação Fixe", "")).unwrap();
        fs::write(
            fixture.join(".DirIcon"),
            b"\x89PNG\r\n\x1a\nnot-a-real-png",
        )
        .unwrap();
        let script = dir.join("Fake.AppImage");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\ncp -R \"{}\"/. squashfs-root/\n",
                fixture.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();

        let plan = inspect_local_appimage_in(&script, &home).unwrap();

        assert_eq!(plan.name, "Aplicação Fixe");
        assert_eq!(
            plan.target,
            home.join("Applications/Aplicação-Fixe.AppImage")
        );
        assert_eq!(plan.desktop.exec_args, Vec::<String>::new());
        let icon = plan.icon_source.as_deref().expect("ícone .DirIcon");
        assert_eq!(icon.file_name().unwrap(), ".DirIcon");
        assert_eq!(icon_extension(icon), Some("png"));
        assert!(!home.join("Applications").exists());
        assert!(!home.join(".local").exists());

        drop(plan);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_a_file_that_is_not_an_appimage_before_staging() {
        let dir = temp_dir("invalid");
        let source = dir.join("notes.txt");
        fs::write(&source, "not an AppImage").unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();

        let error = inspect_local_appimage_in(&source, &home).unwrap_err();

        assert!(error.contains("AppImage"), "{error}");
        assert!(!home.join(".cache").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod commit_tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "appmgr-commit-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_appimage(dir: &Path, file_name: &str, desktop_text: &str) -> PathBuf {
        let fixture = dir.join("fixture");
        fs::create_dir_all(&fixture).unwrap();
        fs::write(fixture.join("app.desktop"), desktop_text).unwrap();
        fs::write(
            fixture.join(".DirIcon"),
            b"\x89PNG\r\n\x1a\nfake-png-bytes",
        )
        .unwrap();
        let script = dir.join(file_name);
        fs::write(
            &script,
            format!(
                "#!/bin/sh\ncp -R \"{}\"/. squashfs-root/\n",
                fixture.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[test]
    fn commit_installs_image_desktop_and_icon() {
        let dir = temp_dir("install");
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let source = fake_appimage(
            &dir,
            "Fake.AppImage",
            "[Desktop Entry]\nType=Application\nName=Aplicação Fixe\nExec=/tmp/AppRun --flag %U\nCategories=Utility;\n",
        );

        let plan = inspect_local_appimage_in(&source, &home).unwrap();
        let staging = plan.staging_dir().to_path_buf();
        let target = commit_local_appimage_in(&plan, &home).unwrap();
        drop(plan);

        assert_eq!(target, home.join("Applications/Aplicação-Fixe.AppImage"));
        assert!(target.is_file());
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
        assert!(!staging.exists(), "staging should be cleaned after commit");

        let desktop_path = home
            .join(".local/share/applications/Aplicação-Fixe.desktop");
        let desktop = fs::read_to_string(&desktop_path).unwrap();
        assert!(desktop.contains("Name=Aplicação Fixe\n"), "{desktop}");
        assert!(
            desktop.contains(&format!("Exec=\"{}\" \"--flag\"\n", target.display())),
            "{desktop}"
        );
        assert!(desktop.contains("Icon=Aplicação-Fixe\n"), "{desktop}");

        let icon_path = home.join(".local/share/icons/Aplicação-Fixe.png");
        assert_eq!(
            fs::read(&icon_path).unwrap(),
            b"\x89PNG\r\n\x1a\nfake-png-bytes"
        );

        let integration = crate::install::appimage_integration_paths(&target, &home);
        for path in [&target, &desktop_path, &icon_path] {
            assert!(integration.contains(path), "missing {path:?}");
            assert!(path.exists(), "missing {path:?}");
        }

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replacing_removes_old_icons_and_does_not_duplicate_desktop() {
        let dir = temp_dir("replace");
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let source = fake_appimage(
            &dir,
            "Fake.AppImage",
            "[Desktop Entry]\nType=Application\nName=Aplicação Fixe\nExec=/tmp/AppRun\n",
        );

        let first = inspect_local_appimage_in(&source, &home).unwrap();
        commit_local_appimage_in(&first, &home).unwrap();

        let icons_dir = home.join(".local/share/icons");
        fs::write(icons_dir.join("Aplicação-Fixe.svg"), "old svg").unwrap();
        fs::write(icons_dir.join("Aplicação-Fixe.xpm"), "old xpm").unwrap();

        let desktop_path = home
            .join(".local/share/applications/Aplicação-Fixe.desktop");
        fs::write(&desktop_path, "old desktop").unwrap();

        let second = inspect_local_appimage_in(&source, &home).unwrap();
        commit_local_appimage_in(&second, &home).unwrap();

        assert!(icons_dir.join("Aplicação-Fixe.png").is_file());
        assert!(!icons_dir.join("Aplicação-Fixe.svg").exists());
        assert!(!icons_dir.join("Aplicação-Fixe.xpm").exists());
        let desktop = fs::read_to_string(&desktop_path).unwrap();
        assert!(!desktop.contains("old desktop"));
        assert!(desktop.contains("Exec="));
        let entries: Vec<_> = fs::read_dir(home.join(".local/share/applications"))
            .unwrap()
            .flatten()
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("desktop"))
            .collect();
        assert_eq!(entries.len(), 1);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_when_the_source_is_already_the_target() {
        let dir = temp_dir("same");
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let source = fake_appimage(
            &dir,
            "Fake.AppImage",
            "[Desktop Entry]\nType=Application\nName=Aplicação Fixe\nExec=/tmp/AppRun\n",
        );
        let first = inspect_local_appimage_in(&source, &home).unwrap();
        let target = commit_local_appimage_in(&first, &home).unwrap();
        let before_bytes = fs::read(&target).unwrap();
        let desktop_path = home
            .join(".local/share/applications/Aplicação-Fixe.desktop");
        let before_desktop = fs::read_to_string(&desktop_path).unwrap();

        let plan = inspect_local_appimage_in(&target, &home).unwrap();
        let error = commit_local_appimage_in(&plan, &home).unwrap_err();

        assert_eq!(error, "already installed in ~/Applications");
        assert_eq!(fs::read(&target).unwrap(), before_bytes);
        assert_eq!(fs::read_to_string(&desktop_path).unwrap(), before_desktop);
        assert!(
            !home
                .join("Applications/Aplicação-Fixe.part")
                .exists()
        );
        drop(plan);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn install_appimage_uses_embedded_name_and_the_explicit_destination() {
        let dir = temp_dir("github");
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let source = fake_appimage(
            &dir,
            "Sonora-x86_64.AppImage",
            "[Desktop Entry]\nType=Application\nName=Sonora App\nExec=/tmp/AppRun\n",
        );
        let destination = home.join("Applications/Sonora.AppImage");

        let plan = inspect_appimage_into_in(&source, &destination, &home).unwrap();
        commit_local_appimage_in(&plan, &home).unwrap();

        assert!(destination.is_file());
        let desktop = fs::read_to_string(
            home.join(".local/share/applications/Sonora.desktop"),
        )
        .unwrap();
        assert!(desktop.contains("Name=Sonora App\n"), "{desktop}");
        assert!(desktop.contains(&destination.display().to_string()), "{desktop}");
        assert!(home.join(".local/share/icons/Sonora.png").is_file());
        let entries: Vec<_> = fs::read_dir(home.join(".local/share/applications"))
            .unwrap()
            .flatten()
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("desktop"))
            .collect();
        assert_eq!(entries.len(), 1);

        fs::remove_dir_all(dir).unwrap();
    }
}
