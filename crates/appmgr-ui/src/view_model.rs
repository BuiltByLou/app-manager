use appmgr_core::inventory::{App, InstallKind};

/// Who keeps an app up to date. This is what decides whether the app needs a
/// repository linked at all: a public hub already does it, while a file that
/// came from nowhere can only be updated once it points at one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceTag {
    /// apt or Flathub: the system's own update path.
    Hub,
    /// Installed by App Manager from a GitHub release.
    GitHub,
    /// A file on this machine with no hub and no repository (an AppImage).
    Local,
    /// A locked core system package.
    System,
}

/// Which source tag an app carries. A recorded GitHub source wins, because it
/// is the only channel this app manages. Otherwise the inventory's `hub` flag
/// decides: a repository that can update the app, or a file nothing updates.
pub fn source_tag(app: &App, managed: bool) -> SourceTag {
    if app.kind == InstallKind::System {
        SourceTag::System
    } else if managed {
        SourceTag::GitHub
    } else if app.hub {
        SourceTag::Hub
    } else {
        SourceTag::Local
    }
}

/// Whether `app` matches an already-normalised (trimmed, lowercase) query.
pub fn matches(app: &App, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    app.name.to_lowercase().contains(query)
        || app
            .package
            .as_deref()
            .is_some_and(|package| package.to_lowercase().contains(query))
        || origin_words(app).iter().any(|word| word.contains(query))
}

/// Source words the unified search matches, so "flatpak", "local" or "hub"
/// find apps without changing the source pills.
fn origin_words(app: &App) -> [&'static str; 3] {
    let origin = match app.origin {
        appmgr_core::inventory::Origin::Apt => "apt",
        appmgr_core::inventory::Origin::Flatpak => "flatpak",
        appmgr_core::inventory::Origin::AppImage => "local appimage",
    };
    let channel = if app.kind == InstallKind::System {
        "system"
    } else if app.hub {
        "hub github"
    } else {
        "local github"
    };
    [origin, channel, ""]
}

/// The rows the list shows: search plus the tag filters, sorted by name.
/// Locked system packages stay hidden unless `show_protected` is on.
/// `managed` reports whether an app has a GitHub source recorded; it is only
/// called when a source filter is active.
pub fn visible_rows(
    apps: &[App],
    query: &str,
    kind: Option<InstallKind>,
    source: Option<SourceTag>,
    show_protected: bool,
    managed: impl Fn(&App) -> bool,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut rows: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, app)| {
            if app.kind == InstallKind::System && !show_protected {
                return false;
            }
            if kind.is_some_and(|kind| app.kind != kind) {
                return false;
            }
            if let Some(wanted) = source
                && source_tag(app, managed(app)) != wanted
            {
                return false;
            }
            matches(app, &query)
        })
        .map(|(index, _)| index)
        .collect();
    rows.sort_by_cached_key(|&index| apps[index].name.to_lowercase());
    rows
}

/// Human-readable size: "512 B", "12 kB", "58.2 MB", "1.4 GB".
pub fn format_size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.0} kB", bytes as f64 / 1_000.0),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
        _ => format!("{:.1} GB", bytes as f64 / 1_000_000_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use appmgr_core::inventory::Origin;

    fn app(name: &str, kind: InstallKind, origin: Origin) -> App {
        App {
            id: format!(
                "{}:{name}",
                match origin {
                    Origin::Apt => "apt",
                    Origin::Flatpak => "flatpak",
                    Origin::AppImage => "appimage",
                }
            ),
            name: name.to_owned(),
            description: None,
            version: Some("1.0".to_owned()),
            icon: None,
            origin,
            kind,
            hub: origin != Origin::AppImage,
            protected: false,
            size_bytes: 0,
            package: Some(name.to_owned()),
            exec: None,
        }
    }

    fn sample() -> Vec<App> {
        vec![
            app("zsh", InstallKind::User, Origin::Apt),
            app("Firefox", InstallKind::PreInstalled, Origin::Apt),
            app("brave", InstallKind::User, Origin::Flatpak),
            app("Tool", InstallKind::User, Origin::AppImage),
            app("Driver", InstallKind::System, Origin::Apt),
        ]
    }

    fn names<'a>(apps: &'a [App], rows: &[usize]) -> Vec<&'a str> {
        rows.iter()
            .map(|&index| apps[index].name.as_str())
            .collect()
    }

    fn none_managed(_: &App) -> bool {
        false
    }

    #[test]
    fn filters_by_name_ignoring_case() {
        let apps = sample();
        let found = visible_rows(&apps, "FIREF", None, None, true, none_managed);
        assert_eq!(names(&apps, &found), vec!["Firefox"]);
    }

    #[test]
    fn filters_by_package_name() {
        let apps = sample();
        let found = visible_rows(&apps, "driver", None, None, true, none_managed);
        assert_eq!(names(&apps, &found), vec!["Driver"]);
    }

    #[test]
    fn sorts_alphabetically_ignoring_case() {
        let apps = sample();
        let rows = visible_rows(&apps, "", None, None, true, none_managed);
        assert_eq!(
            names(&apps, &rows),
            vec!["brave", "Driver", "Firefox", "Tool", "zsh"]
        );
    }

    #[test]
    fn filters_by_classification() {
        let apps = sample();
        let rows = visible_rows(&apps, "", Some(InstallKind::User), None, true, none_managed);
        assert_eq!(names(&apps, &rows), vec!["brave", "Tool", "zsh"]);
    }

    #[test]
    fn a_hub_app_is_one_apt_or_flatpak_keeps() {
        let apps = sample();
        let rows = visible_rows(&apps, "", None, Some(SourceTag::Hub), true, none_managed);
        assert_eq!(
            names(&apps, &rows),
            vec!["brave", "Firefox", "zsh"],
            "system packages are selected by the System source, not Hub"
        );
    }

    #[test]
    fn an_unmanaged_appimage_is_local() {
        let apps = sample();
        let rows = visible_rows(&apps, "", None, Some(SourceTag::Local), true, none_managed);
        assert_eq!(names(&apps, &rows), vec!["Tool"]);
        assert_eq!(
            source_tag(apps.iter().find(|app| app.name == "Tool").unwrap(), false),
            SourceTag::Local
        );
    }

    #[test]
    fn an_apt_package_without_a_remote_origin_is_local() {
        let mut app_manager = app("app-manager", InstallKind::User, Origin::Apt);
        app_manager.hub = false;
        assert_eq!(source_tag(&app_manager, false), SourceTag::Local);
        assert_eq!(source_tag(&app_manager, true), SourceTag::GitHub);
    }

    #[test]
    fn github_wins_over_where_the_package_came_from() {
        let apps = sample();
        let managed = |app: &App| app.name == "zsh";
        let rows = visible_rows(&apps, "", None, Some(SourceTag::GitHub), true, managed);
        assert_eq!(names(&apps, &rows), vec!["zsh"]);
        let rows = visible_rows(&apps, "", None, Some(SourceTag::Hub), true, managed);
        assert_eq!(names(&apps, &rows), vec!["brave", "Firefox"]);
    }

    #[test]
    fn combines_search_and_both_filters() {
        let apps = sample();
        let rows = visible_rows(
            &apps,
            "o",
            Some(InstallKind::User),
            Some(SourceTag::Local),
            true,
            none_managed,
        );
        assert_eq!(names(&apps, &rows), vec!["Tool"]);
    }

    #[test]
    fn no_match_means_empty() {
        let apps = sample();
        assert!(
            visible_rows(
                &apps,
                "firefox",
                Some(InstallKind::User),
                None,
                true,
                none_managed
            )
            .is_empty()
        );
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1_000), "1 kB");
        assert_eq!(format_size(58_200_000), "58.2 MB");
        assert_eq!(format_size(1_400_000_000), "1.4 GB");
    }
}
