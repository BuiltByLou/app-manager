mod i18n;
mod local;
mod prefs;
mod view_model;

use cosmic::app::{Core, Settings, Task};
use cosmic::iced::{Alignment, Background, Border, Color, Font, Length, Size};
use cosmic::widget::toaster::{Toast, ToastId, Toasts};
use cosmic::widget::{self, button, container, scrollable, text};
use cosmic::{Application, Element};

use appmgr_core::appimage::{LocalAppImageInstall, commit_local_appimage};
use appmgr_core::github::{Asset, AssetKind, Release, Repo, fetch_latest, installable_assets};
use appmgr_core::install::{
    appimage_integration_paths, cache_dir, deb_package_name, download, install_appimage,
    install_apt_package, install_deb, install_flatpak, install_flatpak_id, install_flatpak_ref,
    stable_appimage_path,
};
use appmgr_core::inventory::{App as InstalledApp, InstallKind, Origin, build_inventory};
use appmgr_core::leftovers::{Leftover, append_history, find_leftovers, trash_paths};
use appmgr_core::real::RealProbe;
use appmgr_core::registry::{ManagedApp, Registry};
use appmgr_core::removal::{
    RemovalPlan, authorize, is_authorized, keep_sudo_alive, plan_for, removal_command, run_removal,
};
use appmgr_core::updates::{UpdateCheck, UpdateStatus, evaluate, is_newer};
use appmgr_core::version;
use prefs::Preferences;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use view_model::{SourceTag, format_size, source_tag, visible_rows};

const APP_ID: &str = "io.github.builtbylou.app_manager";
const SEARCH_INPUT_ID: &str = "app-manager-search";

fn main() -> cosmic::iced::Result {
    let settings = Settings::default().size(Size::new(1000.0, 680.0));
    cosmic::app::run::<AppManager>(settings, ())
}

fn source_tag_label(tag: SourceTag) -> String {
    match tag {
        SourceTag::Hub => fl!("tag-hub"),
        SourceTag::GitHub => fl!("tag-github"),
        SourceTag::Local => fl!("tag-local"),
        SourceTag::System => fl!("tag-system"),
    }
}

const ACCENT_DARK: Color = Color::from_rgb(0.231, 0.510, 0.965);
const ACCENT_LIGHT: Color = Color::from_rgb(0.145, 0.388, 0.922);
const BG_DARK: Color = Color::from_rgb(0.086, 0.098, 0.129);
const BG_LIGHT: Color = Color::from_rgb(0.953, 0.965, 0.980);

fn is_dark(theme: &cosmic::Theme) -> bool {
    theme.cosmic().is_dark
}

fn accent(theme: &cosmic::Theme) -> Color {
    if is_dark(theme) {
        ACCENT_DARK
    } else {
        ACCENT_LIGHT
    }
}

fn surface(theme: &cosmic::Theme, alpha: f32) -> Color {
    if is_dark(theme) {
        Color::from_rgba(1.0, 1.0, 1.0, alpha)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, (alpha + 0.45).min(0.92))
    }
}

fn ink(theme: &cosmic::Theme) -> Color {
    if is_dark(theme) {
        Color::from_rgb(0.973, 0.980, 0.988)
    } else {
        Color::from_rgb(0.059, 0.090, 0.165)
    }
}

fn muted_ink(theme: &cosmic::Theme) -> Color {
    if is_dark(theme) {
        Color::from_rgb(0.580, 0.639, 0.722)
    } else {
        Color::from_rgb(0.420, 0.447, 0.502)
    }
}

fn hairline(theme: &cosmic::Theme, dark_alpha: f32, light_alpha: f32) -> Color {
    if is_dark(theme) {
        Color::from_rgba(1.0, 1.0, 1.0, dark_alpha)
    } else {
        Color::from_rgba(0.059, 0.090, 0.165, light_alpha)
    }
}

fn root_style(theme: &cosmic::Theme) -> container::Style {
    let background = if is_dark(theme) {
        Color { a: 0.78, ..BG_DARK }
    } else {
        Color {
            a: 0.84,
            ..BG_LIGHT
        }
    };
    container::Style {
        background: Some(Background::Color(background)),
        text_color: Some(ink(theme)),
        border: Border {
            color: hairline(theme, 0.12, 0.12),
            width: 1.0,
            radius: 20.0.into(),
        },
        ..Default::default()
    }
}

fn panel_style(theme: &cosmic::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(surface(theme, 0.05))),
        text_color: Some(ink(theme)),
        border: Border {
            color: hairline(theme, 0.10, 0.08),
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

fn inspector_style(theme: &cosmic::Theme) -> container::Style {
    let background = if is_dark(theme) {
        Color::from_rgba(0.051, 0.063, 0.086, 0.86)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.78)
    };
    container::Style {
        background: Some(Background::Color(background)),
        text_color: Some(ink(theme)),
        border: Border {
            color: hairline(theme, 0.10, 0.09),
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

fn row_style(theme: &cosmic::Theme, selected: bool, dimmed: bool) -> container::Style {
    let background = if selected {
        let mut color = accent(theme);
        color.a = if is_dark(theme) { 0.20 } else { 0.12 };
        color
    } else {
        surface(theme, 0.045)
    };
    container::Style {
        background: Some(Background::Color(background)),
        text_color: Some(if dimmed { muted_ink(theme) } else { ink(theme) }),
        border: Border {
            color: if selected {
                accent(theme)
            } else {
                hairline(theme, 0.06, 0.06)
            },
            width: 1.0,
            radius: 12.0.into(),
        },
        ..Default::default()
    }
}

fn badge_style(
    theme: &cosmic::Theme,
    rgb: (f32, f32, f32),
    dark_text: (f32, f32, f32),
) -> container::Style {
    let background = if is_dark(theme) {
        Color::from_rgba(rgb.0, rgb.1, rgb.2, 0.18)
    } else {
        Color::from_rgba(rgb.0, rgb.1, rgb.2, 0.14)
    };
    let text_color = if is_dark(theme) {
        Color::from_rgb(dark_text.0, dark_text.1, dark_text.2)
    } else {
        Color::from_rgb(rgb.0 * 0.78, rgb.1 * 0.7, rgb.2 * 0.7)
    };
    container::Style {
        background: Some(Background::Color(background)),
        text_color: Some(text_color),
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn neutral_badge_style(theme: &cosmic::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(surface(theme, 0.07))),
        text_color: Some(muted_ink(theme)),
        border: Border {
            color: hairline(theme, 0.12, 0.10),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    GitHub,
    Local,
    Hub,
}

impl Tab {
    fn label(self) -> String {
        match self {
            Self::GitHub => fl!("tab-github"),
            Self::Local => fl!("tab-local"),
            Self::Hub => fl!("tab-hub-view"),
        }
    }
}

fn kind_label(kind: InstallKind) -> String {
    match kind {
        InstallKind::User => fl!("tag-user"),
        InstallKind::PreInstalled => fl!("tag-preinstalled"),
        InstallKind::System => fl!("tag-system"),
    }
}

/// The modal currently on screen, if any.
enum Dialog {
    /// Asks for the administrator password once for the whole session.
    Auth {
        pending: Option<InstalledApp>,
        checking: bool,
        error: Option<String>,
    },
    /// One-sentence confirmation from the three-dot menu.
    QuickConfirm {
        app: InstalledApp,
        dont_ask: bool,
    },
    /// Asks apt whether anything else would go, behind a quick removal.
    QuickCheck {
        app: InstalledApp,
    },
    /// Computes the full plan for a removal started from the details panel.
    Planning {
        app: InstalledApp,
    },
    /// Full plan with packages, dependents and kept libraries.
    Plan {
        app: InstalledApp,
        plan: RemovalPlan,
    },
    Running,
    Leftovers {
        items: Vec<Leftover>,
    },
    Failed {
        error: String,
    },
    /// Asks which GitHub repository an already installed app came from.
    LinkSource {
        app: InstalledApp,
        url: String,
        error: Option<String>,
    },
    Updating {
        name: String,
    },
    UpdateFailed {
        error: String,
    },
    /// Confirms replacing an AppImage that already lives in ~/Applications.
    LocalAppImage {
        plan: LocalAppImageInstall,
    },
}

#[derive(Debug, Clone)]
pub enum Message {
    Refresh,
    Loaded(Vec<InstalledApp>),
    Search(String),
    /// Rows carry their index so the view never clones an id to build a message.
    OpenDetails(usize),

    CloseDetail,
    DetailRemovePrompt(bool),
    LaunchApp(usize),
    CopySource(String),
    ToggleProtected,
    OpenMenu(usize),
    CloseMenu,
    StartQuickRemoval(usize),
    StartDetailedRemoval(usize),
    ToggleDontAsk(bool),
    ConfirmQuick,
    CancelDialog,
    QuickChecked {
        id: String,
        plan: RemovalPlan,
    },
    PlanReady {
        id: String,
        plan: RemovalPlan,
    },
    ConfirmPlan,
    AuthChecked(bool),
    PasswordChanged(String),
    SubmitPassword,
    AuthResult(Result<(), String>),
    SkipAuth,
    Removed {
        app: InstalledApp,
        result: Result<Vec<Leftover>, String>,
    },
    TrashLeftovers,
    LeftoversTrashed,
    SetConfirmRemovals(bool),
    MaintUrl(String),
    MaintSuggestion(String),
    LoadRepo,
    RepoLoaded(Result<(Repo, Release), String>),
    InstallAsset(AssetKind),
    AssetInstalled(Result<String, String>),
    ChooseLocalAppImage,
    LocalAppImageChosen(Result<Option<PathBuf>, String>),
    SelectLocalFile(PathBuf),
    LocalInspected(Result<local::LocalPlan, String>),
    ConfirmLocalPlan,
    LocalOtherInstalled(Result<String, String>),
    ConfirmLocalAppImage,
    LocalAppImageInstalled(Result<PathBuf, String>),
    SetTab(Tab),
    SetTheme(prefs::ThemeMode),
    FocusSearch,
    ClearSearch,
    Escape,
    MoveSelection(i32),
    CloseToast(ToastId),
    SelectAsset(AssetKind),
    HubQuery(String),
    HubSearch,
    HubResults(Result<Vec<local::HubResult>, String>),
    InstallHub(usize),
    HubInstalled(Result<String, String>),
    DismissLocalPlan,
    CheckUpdates,
    CheckApp(usize),
    UpdatesChecked(Vec<(String, UpdateCheck)>),
    ApplyUpdate(usize),
    Updated {
        result: Result<UpdateDone, String>,
    },
    LinkSource(usize),
    SourceUrl(String),
    SaveSource,
    OpenUrl(String),
    SetKindFilter(Option<InstallKind>),
    SetSourceFilter(Option<SourceTag>),
    ToggleMaintainer,
}

/// What a finished update leaves behind for the UI.
#[derive(Debug, Clone)]
pub struct UpdateDone {
    pub old_id: String,
    pub new_id: String,
    pub latest: String,
    pub message: String,
}

pub struct AppManager {
    core: Core,
    apps: Vec<InstalledApp>,
    /// Subtitle and icon per app, resolved once when the inventory loads.
    /// Rebuilding them on every redraw is what made long lists feel heavy.
    subtitles: Vec<String>,
    icons: Vec<widget::icon::Handle>,
    /// (classification, source) tag labels per app, resolved with the icons.
    tags: Vec<(String, String)>,
    /// The unified list, recomputed only when the inventory, the search or a
    /// filter changes. Rows are indices into `apps`.
    all_rows: Vec<usize>,
    query: String,
    /// Active tag filters. `None` means "every value of that tag".
    kind_filter: Option<InstallKind>,
    source_filter: Option<SourceTag>,
    /// Whether the "install from GitHub" view is open.
    show_maintainer: bool,
    loading: bool,
    /// Id of the app whose row is highlighted.
    selected: Option<String>,
    /// Id of the app whose details panel is open.
    detail: Option<String>,
    /// Inline remove confirmation inside the inspector.
    detail_remove_prompt: bool,
    /// Whether locked system apps are listed.
    show_protected: bool,
    /// Id of the app whose three-dot menu is open.
    menu: Option<String>,
    dialog: Option<Dialog>,
    /// Sudo already holds an authorization for this session.
    authorized: bool,
    keepalive_started: bool,
    password: String,
    /// Persisted: ask before a quick removal.
    confirm_removals: bool,
    /// GitHub source recorded for apps installed from a release.
    registry: Registry,
    /// Last update check per app id.
    updates: HashMap<String, UpdateCheck>,
    /// Apps with a check in flight.
    checking_updates: HashSet<String>,
    checking_all: bool,
    update_note: String,
    /// Theme persisted in the preferences file.
    theme: prefs::ThemeMode,
    /// Discreet notifications shown in the bottom-left corner.
    toasts: Toasts<Message>,
    /// Installer page state.
    tab: Tab,
    maint_url: String,
    maint_repo: Option<Repo>,
    maint_release: Option<Release>,
    /// Installable assets of `maint_release`, filtered once when it loads.
    maint_assets: Vec<Asset>,
    maint_selected_asset: Option<AssetKind>,
    maint_status: String,
    maint_working: bool,
    /// Local file tab state.
    local_plan: Option<local::LocalPlan>,
    local_status: String,
    local_busy: bool,
    recent_local: Vec<PathBuf>,
    /// Hub tab state.
    hub_query: String,
    hub_results: Vec<local::HubResult>,
    hub_error: Option<String>,
    hub_searching: bool,
    hub_installing: Option<usize>,
}

impl Application for AppManager {
    /// Tasks here spawn processes that block (dpkg, apt, curl, gio). A
    /// single worker thread would make them queue behind each other, so the
    /// runtime gets a pool.
    type Executor = cosmic::executor::multi::Executor;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: ()) -> (Self, Task<Message>) {
        let prefs = Preferences::load();
        let theme = prefs.theme;
        (
            Self {
                core,
                apps: Vec::new(),
                subtitles: Vec::new(),
                icons: Vec::new(),
                tags: Vec::new(),
                all_rows: Vec::new(),
                query: String::new(),
                kind_filter: None,
                source_filter: None,
                show_maintainer: false,
                loading: true,
                selected: None,
                detail: None,
                detail_remove_prompt: false,
                show_protected: false,
                menu: None,
                dialog: None,
                authorized: false,
                keepalive_started: false,
                password: String::new(),
                confirm_removals: prefs.confirm_removals,
                registry: Registry::load(),
                updates: HashMap::new(),
                checking_updates: HashSet::new(),
                checking_all: false,
                update_note: String::new(),
                theme,
                toasts: Toasts::new(Message::CloseToast),
                tab: Tab::GitHub,
                maint_url: String::new(),
                maint_repo: None,
                maint_release: None,
                maint_assets: Vec::new(),
                maint_selected_asset: None,
                maint_status: String::new(),
                maint_working: false,
                local_plan: None,
                local_status: String::new(),
                local_busy: false,
                recent_local: local::recent_downloads(),
                hub_query: String::new(),
                hub_results: Vec::new(),
                hub_error: None,
                hub_searching: false,
                hub_installing: None,
            },
            Task::batch([
                load_inventory(),
                check_auth(),
                cosmic::command::set_theme(theme_for(theme)),
            ]),
        )
    }

    fn on_search(&mut self) -> Task<Message> {
        focus_search()
    }

    fn on_escape(&mut self) -> Task<Message> {
        self.update(Message::Escape)
    }

    fn subscription(&self) -> cosmic::iced::Subscription<Message> {
        use cosmic::iced::keyboard::{Event as KeyEvent, Key, key::Named};
        cosmic::iced::event::listen_with(|event, _status, _window| match event {
            cosmic::iced::Event::Keyboard(KeyEvent::KeyPressed { key, modifiers, .. }) => {
                match key.as_ref() {
                    Key::Character(character)
                        if modifiers.control() && character.eq_ignore_ascii_case("k") =>
                    {
                        Some(Message::FocusSearch)
                    }
                    Key::Named(Named::Escape) => Some(Message::Escape),
                    Key::Named(Named::ArrowDown) => Some(Message::MoveSelection(1)),
                    Key::Named(Named::ArrowUp) => Some(Message::MoveSelection(-1)),
                    _ => None,
                }
            }
            cosmic::iced::Event::Window(cosmic::iced::window::Event::FileDropped(paths)) => {
                paths.first().cloned().map(Message::SelectLocalFile)
            }
            _ => None,
        })
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Refresh => {
                self.loading = true;
                self.selected = None;
                self.detail = None;
                self.menu = None;
                load_inventory()
            }
            Message::Loaded(mut apps) => {
                // A managed AppImage uses a stable filename, so its version is
                // not in the name anymore. The source registry still knows it.
                for app in &mut apps {
                    if let Some(managed) = self.registry.get(&app.id) {
                        // The system is the source of truth for what is
                        // installed. The registry only fills the gap for an
                        // AppImage, whose stable filename carries no version.
                        if app.version.is_none() && !managed.installed_version.is_empty() {
                            app.version = Some(managed.installed_version.clone());
                        }
                        // An app installed from GitHub is always the user's app,
                        // even when it came in as a .deb or a system Flatpak.
                        app.kind = InstallKind::User;
                        app.protected = false;
                    }
                }
                self.apps = apps;
                self.loading = false;
                self.rebuild_app_text();
                self.rebuild_rows();
                if self.selected_app().is_none() {
                    self.selected = None;
                }
                if self.detail_app().is_none() {
                    self.detail = None;
                }
                if self.menu_app().is_none() {
                    self.menu = None;
                }
                Task::none()
            }
            Message::Search(query) => {
                self.query = query;
                self.menu = None;
                self.rebuild_rows();
                if let Some(selected) = self.selected.as_deref()
                    && !self.is_visible(selected)
                {
                    self.selected = None;
                }
                Task::none()
            }
            Message::OpenDetails(index) => {
                self.menu = None;
                let Some(id) = self.apps.get(index).map(|app| app.id.clone()) else {
                    return Task::none();
                };
                self.selected = Some(id.clone());
                self.detail = Some(id.clone());
                self.detail_remove_prompt = false;
                // A linked app is checked the first time its details open, so
                // the pane can show the update without hunting for "Check".
                if !self.updates.contains_key(&id)
                    && !self.checking_updates.contains(&id)
                    && let Some(managed) = self.registry.get(&id).cloned()
                {
                    self.checking_updates.insert(id.clone());
                    self.update_note = fl!("update-checking");
                    return check_updates(vec![(id, managed)]);
                }
                Task::none()
            }
            Message::CloseDetail => {
                self.detail = None;
                self.detail_remove_prompt = false;
                Task::none()
            }
            Message::DetailRemovePrompt(show) => {
                self.detail_remove_prompt = show;
                Task::none()
            }
            Message::LaunchApp(index) => {
                let Some(app) = self.apps.get(index).cloned() else {
                    return Task::none();
                };
                match launch_app(&app) {
                    Ok(()) => Task::none(),
                    Err(error) => self.toast(error),
                }
            }
            Message::CopySource(value) => {
                if let Err(error) = copy_to_clipboard(&value) {
                    return self.toast(format!("Could not copy: {error}"));
                }
                self.toast("Copied repository path".to_owned())
            }
            Message::ToggleProtected => {
                self.show_protected = !self.show_protected;
                if !self.show_protected && self.source_filter == Some(SourceTag::System) {
                    self.source_filter = None;
                }
                self.rebuild_rows();
                self.prune_selection();
                Task::none()
            }
            Message::OpenMenu(index) => {
                self.menu = self.apps.get(index).map(|app| app.id.clone());
                Task::none()
            }
            Message::CloseMenu => {
                self.menu = None;
                Task::none()
            }
            Message::StartQuickRemoval(index) => {
                self.menu = None;
                let Some(app) = self.removable_at(index) else {
                    return Task::none();
                };
                if self.confirm_removals {
                    self.dialog = Some(Dialog::QuickConfirm {
                        app,
                        dont_ask: false,
                    });
                    Task::none()
                } else {
                    self.begin_quick_check(app)
                }
            }
            Message::StartDetailedRemoval(index) => {
                self.menu = None;
                let Some(app) = self.removable_at(index) else {
                    return Task::none();
                };
                self.selected = Some(app.id.clone());
                self.dialog = Some(Dialog::Planning { app: app.clone() });
                detailed_plan(app)
            }
            Message::ToggleDontAsk(dont_ask) => {
                if let Some(Dialog::QuickConfirm {
                    dont_ask: current, ..
                }) = &mut self.dialog
                {
                    *current = dont_ask;
                }
                Task::none()
            }
            Message::ConfirmQuick => {
                let Some(Dialog::QuickConfirm { app, dont_ask }) = self.dialog.take() else {
                    return Task::none();
                };
                if dont_ask {
                    self.set_confirm_removals(false);
                }
                self.begin_quick_check(app)
            }
            Message::CancelDialog => {
                self.close_dialog();
                Task::none()
            }
            Message::QuickChecked { id, plan } => {
                let Some(Dialog::QuickCheck { app }) = self.dialog.take() else {
                    return Task::none();
                };
                if app.id != id {
                    self.dialog = Some(Dialog::QuickCheck { app });
                    return Task::none();
                }
                if plan.error.is_some() || !plan.extra_packages.is_empty() {
                    // Safer path: show what else would go before running it.
                    self.dialog = Some(Dialog::Plan { app, plan });
                    Task::none()
                } else {
                    self.execute(app)
                }
            }
            Message::PlanReady { id, plan } => {
                if let Some(Dialog::Planning { app }) = self.dialog.take() {
                    if app.id == id {
                        self.dialog = Some(Dialog::Plan { app, plan });
                    } else {
                        self.dialog = Some(Dialog::Planning { app });
                    }
                }
                Task::none()
            }
            Message::ConfirmPlan => {
                let Some(Dialog::Plan { app, .. }) = self.dialog.take() else {
                    return Task::none();
                };
                self.execute(app)
            }
            Message::AuthChecked(authorized) => {
                self.authorized = authorized;
                if authorized {
                    self.start_keepalive();
                    if matches!(self.dialog, Some(Dialog::Auth { pending: None, .. })) {
                        self.dialog = None;
                    }
                } else if self.dialog.is_none() {
                    self.dialog = Some(Dialog::Auth {
                        pending: None,
                        checking: false,
                        error: None,
                    });
                }
                Task::none()
            }
            Message::PasswordChanged(password) => {
                self.password = password;
                if let Some(Dialog::Auth { error, .. }) = &mut self.dialog {
                    *error = None;
                }
                Task::none()
            }
            Message::SubmitPassword => {
                if let Some(Dialog::Auth {
                    checking, error, ..
                }) = &mut self.dialog
                {
                    *checking = true;
                    *error = None;
                } else {
                    return Task::none();
                }
                let password = std::mem::take(&mut self.password);
                Task::perform(
                    async move {
                        let result = authorize(&password);
                        wipe(password);
                        result
                    },
                    |result| cosmic::Action::App(Message::AuthResult(result)),
                )
            }
            Message::AuthResult(result) => match result {
                Ok(()) => {
                    self.authorized = true;
                    self.start_keepalive();
                    let pending = match self.dialog.take() {
                        Some(Dialog::Auth { pending, .. }) => pending,
                        other => {
                            self.dialog = other;
                            None
                        }
                    };
                    if let Some(app) = pending {
                        self.execute(app)
                    } else {
                        Task::none()
                    }
                }
                Err(error) => {
                    eprintln!("appmgr: administrator authorization failed: {error}");
                    if let Some(Dialog::Auth {
                        checking,
                        error: shown,
                        ..
                    }) = &mut self.dialog
                    {
                        *checking = false;
                        *shown = Some(fl!("auth-failed"));
                    }
                    Task::none()
                }
            },
            Message::SkipAuth => {
                self.close_dialog();
                Task::none()
            }
            Message::Removed { app, result } => match result {
                Ok(items) => {
                    self.registry.remove(&app.id);
                    let _ = self.registry.save();
                    self.updates.remove(&app.id);
                    self.checking_updates.remove(&app.id);
                    if items.is_empty() {
                        if matches!(self.dialog, Some(Dialog::Running)) {
                            self.dialog = None;
                        }
                    } else {
                        self.dialog = Some(Dialog::Leftovers { items });
                    }
                    if self.selected.as_deref() == Some(app.id.as_str()) {
                        self.selected = None;
                    }
                    if self.detail.as_deref() == Some(app.id.as_str()) {
                        self.detail = None;
                    }
                    self.loading = true;
                    load_inventory()
                }
                Err(error) => {
                    if needs_password(&error) {
                        self.authorized = false;
                        if matches!(self.dialog, Some(Dialog::Running) | None) {
                            self.dialog = Some(Dialog::Auth {
                                pending: Some(app),
                                checking: false,
                                error: None,
                            });
                        }
                    } else if matches!(self.dialog, Some(Dialog::Running)) {
                        self.dialog = Some(Dialog::Failed { error });
                    }
                    Task::none()
                }
            },
            Message::TrashLeftovers => {
                let Some(Dialog::Leftovers { items }) = self.dialog.take() else {
                    return Task::none();
                };
                self.dialog = Some(Dialog::Running);
                Task::perform(
                    async move {
                        let paths: Vec<String> = items.into_iter().map(|item| item.path).collect();
                        let _ = trash_paths(&paths);
                    },
                    |_| cosmic::Action::App(Message::LeftoversTrashed),
                )
            }
            Message::LeftoversTrashed => {
                self.dialog = None;
                Task::none()
            }
            Message::SetConfirmRemovals(confirm) => {
                self.set_confirm_removals(confirm);
                Task::none()
            }
            Message::MaintUrl(url) => {
                self.maint_url = url;
                Task::none()
            }
            Message::MaintSuggestion(url) => {
                self.maint_url = url;
                self.update(Message::LoadRepo)
            }
            Message::LoadRepo => {
                let url = self.maint_url.clone();
                self.maint_working = true;
                self.maint_status = "Loading release…".to_owned();
                self.maint_repo = None;
                self.maint_release = None;
                self.maint_assets.clear();
                Task::perform(
                    async move {
                        let repo = Repo::parse(&url)?;
                        let json = fetch_latest(&repo)?;
                        let release = Release::parse_json(&json)?;
                        Ok((repo, release))
                    },
                    |result| cosmic::Action::App(Message::RepoLoaded(result)),
                )
            }
            Message::RepoLoaded(result) => {
                self.maint_working = false;
                match result {
                    Ok((repo, release)) => {
                        self.maint_status = format!("Loaded {}", release.tag);
                        self.maint_assets = installable_assets(&release);
                        self.maint_selected_asset =
                            self.maint_assets.first().map(|asset| asset.kind);
                        self.maint_repo = Some(repo);
                        self.maint_release = Some(release);
                    }
                    Err(error) => {
                        self.maint_status = error;
                    }
                }
                Task::none()
            }
            Message::InstallAsset(kind) => {
                let Some(asset) = self.maint_assets.iter().find(|a| a.kind == kind).cloned() else {
                    self.maint_status = "No asset of that kind found.".to_owned();
                    return Task::none();
                };
                let (Some(repo), Some(release)) =
                    (self.maint_repo.clone(), self.maint_release.clone())
                else {
                    self.maint_status = "Load a repository first.".to_owned();
                    return Task::none();
                };
                self.maint_working = true;
                self.maint_status = format!("Downloading {}…", asset.name);
                Task::perform(
                    async move { install_asset(&repo, &release, &asset) },
                    |result| cosmic::Action::App(Message::AssetInstalled(result)),
                )
            }
            Message::AssetInstalled(result) => {
                self.maint_working = false;
                match result {
                    Ok(message) => {
                        self.maint_status = message.clone();
                        // The installer recorded the repository on disk. Read
                        // it back so the new app is already tagged GitHub and
                        // can be checked for updates without a restart.
                        self.registry = Registry::load();
                        self.loading = true;
                        let reload = load_inventory();
                        let toast = self.toast(message);
                        Task::batch([reload, toast])
                    }
                    Err(error) => {
                        self.maint_status = error;
                        Task::none()
                    }
                }
            }
            Message::ChooseLocalAppImage => {
                if self.local_busy {
                    return Task::none();
                }
                self.local_busy = true;
                self.local_status.clear();
                Task::perform(local::choose_file(), |result| {
                    cosmic::Action::App(Message::LocalAppImageChosen(result))
                })
            }
            Message::LocalAppImageChosen(result) => match result {
                Ok(None) => {
                    self.local_busy = false;
                    Task::none()
                }
                Ok(Some(path)) => self.select_local_file(path),
                Err(error) => {
                    self.local_busy = false;
                    self.local_status = error;
                    Task::none()
                }
            },
            Message::SelectLocalFile(path) => {
                self.show_maintainer = true;
                self.tab = Tab::Local;
                self.select_local_file(path)
            }
            Message::LocalInspected(result) => {
                self.local_busy = false;
                match result {
                    Ok(plan) => {
                        self.local_status.clear();
                        self.local_plan = Some(plan);
                    }
                    Err(error) => {
                        self.local_plan = None;
                        self.local_status = error;
                    }
                }
                Task::none()
            }
            Message::DismissLocalPlan => {
                self.local_plan = None;
                self.local_status.clear();
                Task::none()
            }
            Message::ConfirmLocalPlan => {
                let Some(plan) = self.local_plan.clone() else {
                    return Task::none();
                };
                if let Some(appimage) = plan.appimage {
                    if appimage.target.exists() {
                        self.dialog = Some(Dialog::LocalAppImage { plan: appimage });
                        Task::none()
                    } else {
                        self.local_plan = None;
                        self.start_local_commit(appimage)
                    }
                } else {
                    self.local_plan = None;
                    self.local_busy = true;
                    self.local_status = format!("Installing {}…", plan.name);
                    Task::perform(async move { install_local_plan(plan) }, |result| {
                        cosmic::Action::App(Message::LocalOtherInstalled(result))
                    })
                }
            }
            Message::LocalOtherInstalled(result) => {
                self.local_busy = false;
                match result {
                    Ok(message) => {
                        self.local_status = String::new();
                        self.loading = true;
                        let reload = load_inventory();
                        let toast = self.toast(message);
                        Task::batch([reload, toast])
                    }
                    Err(error) => {
                        self.local_status = error;
                        Task::none()
                    }
                }
            }
            Message::ConfirmLocalAppImage => match self.dialog.take() {
                Some(Dialog::LocalAppImage { plan }) => self.start_local_commit(plan),
                other => {
                    self.dialog = other;
                    Task::none()
                }
            },
            Message::LocalAppImageInstalled(result) => {
                self.local_busy = false;
                match result {
                    Ok(path) => {
                        let name = path
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("AppImage")
                            .to_owned();
                        let mut message = fl!("maint-local-installed", name = name);
                        // A local install is not owned by a GitHub source
                        // anymore. Drop a stale link if one existed.
                        let id = format!("appimage:{}", path.display());
                        let mut registry = Registry::load();
                        if registry.remove(&id).is_some()
                            && let Err(error) = registry.save()
                        {
                            message = format!("{message} (the source could not be saved: {error})");
                        }
                        self.registry = Registry::load();
                        self.loading = true;
                        self.recent_local = local::recent_downloads();
                        let reload = load_inventory();
                        let toast = self.toast(message);
                        Task::batch([reload, toast])
                    }
                    Err(error) => {
                        self.local_status = error;
                        Task::none()
                    }
                }
            }
            Message::CheckUpdates => {
                let entries = self.managed_entries();
                if entries.is_empty() {
                    self.update_note = fl!("update-none");
                    return Task::none();
                }
                self.checking_all = true;
                for (id, _) in &entries {
                    self.checking_updates.insert(id.clone());
                }
                self.update_note = fl!("update-checking");
                check_updates(entries)
            }
            Message::CheckApp(index) => {
                let Some(app) = self.apps.get(index) else {
                    return Task::none();
                };
                let Some(managed) = self.registry.get(&app.id).cloned() else {
                    return Task::none();
                };
                self.checking_updates.insert(app.id.clone());
                self.update_note = fl!("update-checking");
                check_updates(vec![(app.id.clone(), managed)])
            }
            Message::UpdatesChecked(results) => {
                let was_checking_all = self.checking_all;
                for (id, check) in &results {
                    self.checking_updates.remove(id);
                    self.updates.insert(id.clone(), check.clone());
                }
                self.checking_all = !self.checking_updates.is_empty();
                self.update_note = self.update_summary();
                if was_checking_all && !self.checking_all {
                    self.toast(self.update_note.clone())
                } else {
                    Task::none()
                }
            }
            Message::ApplyUpdate(index) => {
                let Some(app) = self.apps.get(index).cloned() else {
                    return Task::none();
                };
                let Some(managed) = self.registry.get(&app.id).cloned() else {
                    return Task::none();
                };
                let Some(check) = self.updates.get(&app.id).cloned() else {
                    return Task::none();
                };
                let (Some(asset), Some(latest)) = (check.asset.clone(), check.latest.clone())
                else {
                    self.dialog = Some(Dialog::UpdateFailed {
                        error: "No installable asset was found for this release.".to_owned(),
                    });
                    return Task::none();
                };
                self.dialog = Some(Dialog::Updating {
                    name: app.name.clone(),
                });
                update_app(app, managed, asset, latest)
            }
            Message::Updated { result } => match result {
                Ok(done) => {
                    self.dialog = None;
                    self.update_note = done.message.clone();
                    self.updates.remove(&done.old_id);
                    self.checking_updates.remove(&done.old_id);
                    self.updates.insert(
                        done.new_id.clone(),
                        UpdateCheck {
                            installed: Some(done.latest.clone()),
                            latest: Some(done.latest.clone()),
                            status: UpdateStatus::UpToDate,
                            asset: None,
                            error: None,
                        },
                    );
                    self.selected = Some(done.new_id.clone());
                    self.detail = Some(done.new_id);
                    // The worker wrote the new source to disk; pick it up so
                    // the list does not show a freshly updated app as local.
                    self.registry = Registry::load();
                    self.loading = true;
                    load_inventory()
                }
                Err(error) => {
                    self.dialog = Some(Dialog::UpdateFailed { error });
                    Task::none()
                }
            },
            Message::LinkSource(index) => {
                let Some(app) = self.apps.get(index).cloned() else {
                    return Task::none();
                };
                let url = self
                    .registry
                    .get(&app.id)
                    .map(|managed| format!("https://github.com/{}", managed.repo))
                    .unwrap_or_default();
                self.dialog = Some(Dialog::LinkSource {
                    app,
                    url,
                    error: None,
                });
                Task::none()
            }
            Message::SourceUrl(url) => {
                if let Some(Dialog::LinkSource {
                    url: current,
                    error,
                    ..
                }) = &mut self.dialog
                {
                    *current = url;
                    *error = None;
                }
                Task::none()
            }
            Message::SaveSource => {
                let Some(Dialog::LinkSource { app, url, .. }) = self.dialog.take() else {
                    return Task::none();
                };
                let repo = match Repo::parse(&url) {
                    Ok(repo) => repo,
                    Err(_) => {
                        self.dialog = Some(Dialog::LinkSource {
                            app,
                            url,
                            error: Some(fl!("source-invalid")),
                        });
                        return Task::none();
                    }
                };
                let managed = ManagedApp {
                    repo: repo.slug(),
                    format: managed_kind(app.origin).as_str().to_owned(),
                    asset: self
                        .registry
                        .get(&app.id)
                        .map(|managed| managed.asset.clone())
                        .unwrap_or_default(),
                    installed_version: app.version.clone().unwrap_or_default(),
                    package: app.package.clone(),
                    path: appimage_path(&app),
                };
                self.registry.insert(app.id.clone(), managed.clone());
                if let Err(error) = self.registry.save() {
                    self.dialog = Some(Dialog::LinkSource {
                        app,
                        url,
                        error: Some(error),
                    });
                    return Task::none();
                }
                self.update_note = fl!("source-saved");
                // The row tag may just have changed from Deb/Flatpak to GitHub.
                self.rebuild_app_text();
                self.rebuild_rows();
                self.checking_updates.insert(app.id.clone());
                check_updates(vec![(app.id.clone(), managed)])
            }
            Message::OpenUrl(url) => {
                let _ = std::process::Command::new("xdg-open").arg(url).spawn();
                Task::none()
            }
            Message::SetKindFilter(kind) => {
                self.kind_filter = kind;
                self.rebuild_rows();
                self.prune_selection();
                Task::none()
            }
            Message::SetSourceFilter(origin) => {
                self.source_filter = origin;
                self.rebuild_rows();
                self.prune_selection();
                Task::none()
            }
            Message::SetTab(tab) => {
                self.tab = tab;
                if tab == Tab::Local {
                    self.recent_local = local::recent_downloads();
                }
                Task::none()
            }
            Message::SetTheme(mode) => {
                self.theme = mode;
                Preferences {
                    confirm_removals: self.confirm_removals,
                    theme: mode,
                }
                .save();
                cosmic::command::set_theme(theme_for(mode))
            }
            Message::FocusSearch => {
                if self.show_maintainer {
                    Task::none()
                } else {
                    focus_search()
                }
            }
            Message::ClearSearch => {
                self.query.clear();
                self.rebuild_rows();
                focus_search()
            }
            Message::Escape => {
                if self.dialog.is_some() {
                    self.close_dialog();
                } else if self.menu.is_some() {
                    self.menu = None;
                } else if self.local_plan.is_some() {
                    self.local_plan = None;
                } else if !self.query.is_empty() {
                    self.query.clear();
                    self.rebuild_rows();
                }
                Task::none()
            }
            Message::MoveSelection(delta) => {
                if self.show_maintainer || self.all_rows.is_empty() {
                    return Task::none();
                }
                let current = self.selected.as_deref().and_then(|id| {
                    self.all_rows
                        .iter()
                        .position(|&index| self.apps[index].id == id)
                });
                let position = match (current, delta >= 0) {
                    (Some(position), true) => (position + 1).min(self.all_rows.len() - 1),
                    (Some(position), false) => position.saturating_sub(1),
                    (None, true) => 0,
                    (None, false) => self.all_rows.len() - 1,
                };
                if let Some(&index) = self.all_rows.get(position) {
                    let id = self.apps[index].id.clone();
                    self.selected = Some(id.clone());
                    self.detail = Some(id);
                    self.menu = None;
                }
                Task::none()
            }
            Message::CloseToast(id) => {
                self.toasts.remove(id);
                Task::none()
            }
            Message::SelectAsset(kind) => {
                self.maint_selected_asset = Some(kind);
                Task::none()
            }
            Message::HubQuery(query) => {
                self.hub_query = query;
                Task::none()
            }
            Message::HubSearch => {
                let query = self.hub_query.trim().to_owned();
                if query.is_empty() {
                    self.hub_results.clear();
                    self.hub_error = None;
                    return Task::none();
                }
                if self.hub_searching {
                    return Task::none();
                }
                self.hub_searching = true;
                self.hub_error = None;
                Task::perform(async move { local::hub_search(&query) }, |result| {
                    cosmic::Action::App(Message::HubResults(result))
                })
            }
            Message::HubResults(result) => {
                self.hub_searching = false;
                match result {
                    Ok(results) => {
                        self.hub_results = results;
                        self.hub_error = None;
                    }
                    Err(error) => {
                        self.hub_results.clear();
                        self.hub_error = Some(error);
                    }
                }
                Task::none()
            }
            Message::InstallHub(index) => {
                if self.hub_installing.is_some() {
                    return Task::none();
                }
                let Some(result) = self.hub_results.get(index).cloned() else {
                    return Task::none();
                };
                self.hub_installing = Some(index);
                self.hub_error = None;
                Task::perform(async move { install_hub(result) }, |result| {
                    cosmic::Action::App(Message::HubInstalled(result))
                })
            }
            Message::HubInstalled(result) => {
                self.hub_installing = None;
                match result {
                    Ok(message) => {
                        self.loading = true;
                        let reload = load_inventory();
                        let toast = self.toast(message);
                        Task::batch([reload, toast])
                    }
                    Err(error) => {
                        self.hub_error = Some(error);
                        Task::none()
                    }
                }
            }
            Message::ToggleMaintainer => {
                self.show_maintainer = !self.show_maintainer;
                if self.show_maintainer {
                    self.recent_local = local::recent_downloads();
                }
                self.selected = None;
                self.detail = None;
                self.menu = None;
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let theme = cosmic::theme::active();
        let check_label = if self.checking_all {
            fl!("update-checking")
        } else {
            fl!("update-check-all")
        };
        let check = if self.checking_all {
            button::standard(check_label)
        } else {
            button::standard(check_label).on_press(Message::CheckUpdates)
        };
        let install_label = if self.show_maintainer {
            fl!("nav-apps")
        } else {
            fl!("nav-maintainer")
        };
        let install = if self.show_maintainer {
            button::standard(install_label).on_press(Message::ToggleMaintainer)
        } else {
            button::suggested(install_label).on_press(Message::ToggleMaintainer)
        };

        let dark_label = "Dark Frost";
        let light_label = "Light Frost";
        let dark_button = if self.theme == prefs::ThemeMode::Dark {
            button::suggested(dark_label).on_press(Message::SetTheme(prefs::ThemeMode::Dark))
        } else {
            button::text(dark_label).on_press(Message::SetTheme(prefs::ThemeMode::Dark))
        };
        let light_button = if self.theme == prefs::ThemeMode::Light {
            button::suggested(light_label).on_press(Message::SetTheme(prefs::ThemeMode::Light))
        } else {
            button::text(light_label).on_press(Message::SetTheme(prefs::ThemeMode::Light))
        };

        let app_mark: Element<'_, Message> =
            container(widget::icon::from_name("system-software-install-symbolic").size(26))
                .padding(8)
                .class(cosmic::theme::Container::custom(|theme| container::Style {
                    background: Some(Background::Color(accent(theme))),
                    text_color: Some(Color::WHITE),
                    border: Border {
                        radius: 10.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }))
                .into();

        let heading = widget::column![
            text::title3(fl!("app-title")),
            text(self.header_subtitle())
                .size(12)
                .class(cosmic::theme::Text::Color(muted_ink(&theme))),
        ]
        .spacing(1);

        let header = container(
            widget::row![
                app_mark,
                heading,
                widget::Space::new().width(Length::Fill),
                widget::row![dark_button, light_button].spacing(2),
                install,
                check,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([12, 16])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(panel_style));

        let mut content = widget::column![header].spacing(10);
        if !self.update_note.is_empty() {
            content = content.push(
                text::caption(self.update_note.clone())
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
        }

        if self.show_maintainer {
            content = content.push(self.maintainer_page());
        } else {
            let list_column =
                widget::column![self.search_row(), self.filter_row(), self.list_page(),]
                    .spacing(10)
                    .width(Length::Fill)
                    .height(Length::Fill);

            let inspector: Element<'_, Message> = if let Some((index, app)) = self.detail_app() {
                self.detail(index, app)
            } else {
                self.empty_inspector()
            };

            content = content.push(
                widget::row![list_column, inspector]
                    .spacing(14)
                    .height(Length::Fill),
            );
        }

        let root: Element<'_, Message> =
            container(content.padding(16).width(Length::Fill).height(Length::Fill))
                .class(cosmic::theme::Container::custom(root_style))
                .into();
        widget::toaster(&self.toasts, root).into()
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        self.removal_dialog()
    }
}

impl AppManager {
    fn selected_app(&self) -> Option<&InstalledApp> {
        let id = self.selected.as_deref()?;
        self.apps.iter().find(|app| app.id == id)
    }

    fn detail_app(&self) -> Option<(usize, &InstalledApp)> {
        let id = self.detail.as_deref()?;
        let index = self.apps.iter().position(|app| app.id == id)?;
        Some((index, &self.apps[index]))
    }

    fn menu_app(&self) -> Option<&InstalledApp> {
        let id = self.menu.as_deref()?;
        self.apps.iter().find(|app| app.id == id)
    }

    fn removable_at(&self, index: usize) -> Option<InstalledApp> {
        self.apps.get(index).filter(|app| !app.protected).cloned()
    }

    /// Recomputes the unified list. Only called when the inventory, the search
    /// or a filter changes — never from `view`.
    fn rebuild_rows(&mut self) {
        let registry = &self.registry;
        self.all_rows = visible_rows(
            &self.apps,
            &self.query,
            self.kind_filter,
            self.source_filter,
            self.show_protected,
            |app| registry.get(&app.id).is_some(),
        );
    }

    /// Row text and icons, resolved once per inventory load.
    fn rebuild_app_text(&mut self) {
        self.subtitles = self.apps.iter().map(subtitle).collect();
        self.icons = self.apps.iter().map(app_icon).collect();
        self.tags = self
            .apps
            .iter()
            .map(|app| {
                (
                    kind_label(app.kind),
                    source_tag_label(source_tag(app, self.registry.get(&app.id).is_some())),
                )
            })
            .collect();
    }

    /// Registered sources that still match an app in the inventory.
    fn managed_entries(&self) -> Vec<(String, ManagedApp)> {
        let installed: HashSet<&str> = self.apps.iter().map(|app| app.id.as_str()).collect();
        self.registry
            .apps
            .iter()
            .filter(|(id, _)| installed.contains(id.as_str()))
            .map(|(id, managed)| (id.clone(), managed.clone()))
            .collect()
    }

    /// The line above the search bar. It always names the app it is about: a
    /// bare "1 check failed" leaves the user guessing which one broke.
    fn update_summary(&self) -> String {
        let mut available = Vec::new();
        let mut unknown = Vec::new();
        let mut failed = Vec::new();

        for (id, check) in &self.updates {
            let name = self
                .apps
                .iter()
                .find(|app| &app.id == id)
                .map(|app| app.name.clone())
                .unwrap_or_else(|| id.clone());
            match check.status {
                UpdateStatus::Available => available.push(name),
                UpdateStatus::Unknown => unknown.push(name),
                UpdateStatus::Failed => {
                    failed.push((name, check.error.clone().unwrap_or_default()));
                }
                UpdateStatus::UpToDate => {}
            }
        }
        available.sort();
        unknown.sort();
        failed.sort_by(|left, right| left.0.cmp(&right.0));

        let mut parts = Vec::new();
        if !available.is_empty() {
            parts.push(fl!(
                "update-available-note",
                count = (available.len() as i64),
                names = available.join(", ")
            ));
        }
        if !unknown.is_empty() {
            parts.push(fl!(
                "update-unknown-note",
                count = (unknown.len() as i64),
                names = unknown.join(", ")
            ));
        }
        match failed.len() {
            0 => {}
            1 => {
                let (name, error) = &failed[0];
                parts.push(fl!(
                    "update-failed-note",
                    name = name.clone(),
                    error = shorten(error, 140)
                ));
            }
            count => {
                let names = failed
                    .iter()
                    .map(|(name, _)| name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                parts.push(fl!(
                    "update-failed-many",
                    count = (count as i64),
                    names = names
                ));
            }
        }

        if parts.is_empty() {
            fl!("update-all-current")
        } else {
            parts.join(" · ")
        }
    }

    fn is_checking(&self, id: &str) -> bool {
        self.checking_updates.contains(id)
    }

    /// Drops a selection or details panel that a filter just hid.
    fn prune_selection(&mut self) {
        if let Some(selected) = self.selected.clone()
            && !self.is_visible(&selected)
        {
            self.selected = None;
        }
        if let Some(detail) = self.detail.clone()
            && !self.is_visible(&detail)
        {
            self.detail = None;
        }
    }

    /// Whether an app is currently listed after search and filters.
    fn is_visible(&self, id: &str) -> bool {
        let Some(index) = self.apps.iter().position(|app| app.id == id) else {
            return false;
        };
        self.all_rows.contains(&index)
    }

    fn set_confirm_removals(&mut self, confirm: bool) {
        self.confirm_removals = confirm;
        Preferences {
            confirm_removals: confirm,
            theme: self.theme,
        }
        .save();
    }

    fn close_dialog(&mut self) {
        if matches!(self.dialog, Some(Dialog::Auth { .. })) {
            wipe(std::mem::take(&mut self.password));
        }
        self.dialog = None;
    }

    fn toast(&mut self, message: String) -> Task<Message> {
        self.toasts
            .push(Toast::new(message))
            .map(cosmic::Action::App)
    }

    fn select_local_file(&mut self, path: PathBuf) -> Task<Message> {
        self.local_busy = true;
        self.local_status = fl!("maint-local-reading");
        self.local_plan = None;
        Task::perform(async move { local::inspect(&path) }, |result| {
            cosmic::Action::App(Message::LocalInspected(result))
        })
    }

    fn header_subtitle(&self) -> String {
        if self.checking_all {
            return fl!("update-checking");
        }
        let available = self
            .updates
            .values()
            .filter(|check| check.status == UpdateStatus::Available)
            .count();
        if available > 1 {
            format!("{available} updates available")
        } else if available == 1 {
            "1 update available".to_owned()
        } else if !self.update_note.is_empty() {
            self.update_note.clone()
        } else if self.apps.is_empty() {
            "Loading your apps…".to_owned()
        } else {
            "All linked apps are up to date".to_owned()
        }
    }

    fn empty_inspector(&self) -> Element<'_, Message> {
        let theme = cosmic::theme::active();
        container(
            widget::column![
                widget::icon::from_name("system-search-symbolic").size(40),
                text::title3("Details"),
                text::body("Select an app to inspect its version, source and actions.")
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            ]
            .spacing(10)
            .align_x(Alignment::Center)
            .width(Length::Fill),
        )
        .padding(24)
        .width(Length::Fixed(370.0))
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .class(cosmic::theme::Container::custom(inspector_style))
        .into()
    }

    fn start_local_commit(&mut self, plan: LocalAppImageInstall) -> Task<Message> {
        self.local_busy = true;
        self.local_status = fl!("maint-local-installing", name = plan.name.clone());
        self.dialog = None;
        Task::perform(async move { commit_local_appimage(plan) }, |result| {
            cosmic::Action::App(Message::LocalAppImageInstalled(result))
        })
    }

    fn start_keepalive(&mut self) {
        if !self.keepalive_started {
            self.keepalive_started = true;
            keep_sudo_alive();
        }
    }

    /// Checks apt for a quick removal. If it would take other packages with
    /// it, the user sees the full plan before anything runs.
    fn begin_quick_check(&mut self, app: InstalledApp) -> Task<Message> {
        self.dialog = Some(Dialog::QuickCheck { app: app.clone() });
        quick_check(app)
    }

    /// Runs the removal, asking for the administrator password first if it
    /// is needed and not authorized yet.
    fn execute(&mut self, app: InstalledApp) -> Task<Message> {
        match removal_command(&app) {
            Err(error) => {
                self.dialog = Some(Dialog::Failed { error });
                Task::none()
            }
            Ok(command) if command.needs_permission() && !self.authorized => {
                self.dialog = Some(Dialog::Auth {
                    pending: Some(app),
                    checking: false,
                    error: None,
                });
                Task::none()
            }
            Ok(_) => {
                self.dialog = Some(Dialog::Running);
                remove_app(app)
            }
        }
    }

    fn search_row(&self) -> Element<'_, Message> {
        let mut search = widget::text_input(fl!("search-placeholder"), &self.query)
            .id(widget::Id::new(SEARCH_INPUT_ID))
            .on_input(Message::Search)
            .leading_icon(
                widget::icon::from_name("system-search-symbolic")
                    .size(16)
                    .into(),
            )
            .width(Length::Fill);
        if !self.query.is_empty() {
            search = search.trailing_icon(
                button::icon(widget::icon::from_name("edit-clear-symbolic").size(14))
                    .on_press(Message::ClearSearch)
                    .into(),
            );
        }

        let refresh = if self.loading {
            button::standard(fl!("refreshing"))
        } else {
            button::standard(fl!("refresh")).on_press(Message::Refresh)
        };

        widget::row![
            search,
            container(text("Ctrl+K").font(Font::MONOSPACE).size(11))
                .padding([4, 8])
                .class(cosmic::theme::Container::custom(neutral_badge_style)),
            refresh,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// Safety-first filters: manageable categories first, locked system
    /// packages behind an explicit switch, and sources as secondary pills.
    fn filter_row(&self) -> Element<'_, Message> {
        let theme = cosmic::theme::active();
        let mut kinds = widget::row![].spacing(6);
        kinds = kinds.push(self.kind_chip(None, fl!("tag-all")));
        for (kind, label) in [
            (InstallKind::User, fl!("tag-user")),
            (InstallKind::PreInstalled, fl!("tag-preinstalled")),
        ] {
            kinds = kinds.push(self.kind_chip(Some(kind), label));
        }

        let protected_count = self
            .apps
            .iter()
            .filter(|app| app.protected || app.kind == InstallKind::System)
            .count();
        let toggle: Element<'_, Message> = widget::checkbox(self.show_protected)
            .label(format!("{} · {protected_count}", fl!("show-system")))
            .on_toggle(|_| Message::ToggleProtected)
            .into();
        let kind_row = widget::row![kinds, widget::Space::new().width(Length::Fill), toggle]
            .spacing(10)
            .align_y(Alignment::Center);

        let mut sources = widget::row![].spacing(6);
        sources = sources.push(self.source_chip(None, fl!("tag-any-source")));
        for (tag, label) in [
            (SourceTag::GitHub, fl!("tag-github")),
            (SourceTag::Local, fl!("tag-local")),
            (SourceTag::Hub, fl!("tag-hub")),
        ] {
            sources = sources.push(self.source_chip(Some(tag), label));
        }
        if self.show_protected {
            sources = sources.push(self.source_chip(Some(SourceTag::System), fl!("tag-system")));
        }

        widget::column![
            kind_row,
            sources.wrap(),
            text::caption("Locked packages are hidden by default to keep removals safe.")
                .size(11)
                .class(cosmic::theme::Text::Color(muted_ink(&theme))),
        ]
        .spacing(6)
        .into()
    }

    fn kind_chip(&self, kind: Option<InstallKind>, label: String) -> Element<'_, Message> {
        let active = self.kind_filter == kind;
        let next = if active { None } else { kind };
        if active {
            button::suggested(label)
                .on_press(Message::SetKindFilter(next))
                .into()
        } else {
            button::text(label)
                .on_press(Message::SetKindFilter(next))
                .into()
        }
    }

    fn source_chip(&self, tag: Option<SourceTag>, label: String) -> Element<'_, Message> {
        let active = self.source_filter == tag;
        let next = if active { None } else { tag };
        if active {
            button::suggested(label)
                .on_press(Message::SetSourceFilter(next))
                .into()
        } else {
            button::text(label)
                .on_press(Message::SetSourceFilter(next))
                .into()
        }
    }

    /// One row, borrowing its app, its precomputed subtitle and its icon.
    fn row(&self, index: usize) -> Element<'_, Message> {
        let Some(app) = self.apps.get(index) else {
            return widget::Space::new().into();
        };
        let subtitle = self.subtitles.get(index).map(String::as_str).unwrap_or("");
        let icon = self
            .icons
            .get(index)
            .cloned()
            .unwrap_or_else(|| widget::icon::from_name("application-x-executable").handle());
        let tags = self.tags.get(index);
        app_row(
            app,
            RowView {
                subtitle,
                kind: app.kind,
                kind_tag: tags.map(|(kind, _)| kind.as_str()).unwrap_or(""),
                source_tag: tags.map(|(_, source)| source.as_str()).unwrap_or(""),
                icon,
                selected: self.is_selected(&app.id),
                menu_open: self.is_menu_open(&app.id),
                update_latest: self.updates.get(&app.id).and_then(|check| {
                    let latest = check.latest.as_deref()?;
                    is_newer(app.version.as_deref(), latest).then_some(latest)
                }),
            },
            index,
        )
    }

    /// One list for every app. Locked (protected) apps stay at the bottom,
    /// behind a toggle, so they never get in the way of a quick removal.
    fn list_page(&self) -> Element<'_, Message> {
        let theme = cosmic::theme::active();
        let (manageable, protected): (Vec<usize>, Vec<usize>) =
            self.all_rows.iter().copied().partition(|&index| {
                let app = &self.apps[index];
                !app.protected && app.kind != InstallKind::System
            });

        let mut list = widget::column![].spacing(6);
        list = list.push(
            text::caption(fl!("apps-count", count = (self.all_rows.len() as i64)))
                .class(cosmic::theme::Text::Color(muted_ink(&theme))),
        );

        if self.all_rows.is_empty() {
            if self.loading && self.apps.is_empty() {
                list = list.push(text::body(fl!("loading-apps")));
            } else {
                list = list.push(text::body(self.empty_message()));
                let hidden_match = !self.show_protected
                    && !self.query.trim().is_empty()
                    && self
                        .apps
                        .iter()
                        .any(|app| app.kind == InstallKind::System || app.protected);
                if hidden_match {
                    list = list.push(
                        button::suggested(fl!("include-system")).on_press(Message::ToggleProtected),
                    );
                }
            }
        }

        for &index in &manageable {
            list = list.push(self.row(index));
        }

        if !protected.is_empty() {
            list = list.push(
                widget::column![
                    text::caption(format!("{} · {}", fl!("tag-system"), protected.len()))
                        .class(cosmic::theme::Text::Color(muted_ink(&theme))),
                ]
                .padding([8, 2, 2, 2]),
            );
            for &index in &protected {
                list = list.push(self.row(index));
            }
        }

        container(scrollable(list).height(Length::Fill))
            .padding(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .class(cosmic::theme::Container::custom(panel_style))
            .into()
    }

    fn is_selected(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id)
    }

    fn is_menu_open(&self, id: &str) -> bool {
        self.menu.as_deref() == Some(id)
    }

    fn empty_message(&self) -> String {
        if self.query.trim().is_empty() {
            fl!("no-apps")
        } else {
            fl!("no-results")
        }
    }

    fn removal_dialog(&self) -> Option<Element<'_, Message>> {
        let dialog = self.dialog.as_ref()?;
        let mut window = widget::dialog::dialog()
            .title(fl!("remove-title"))
            .max_width(520.0)
            .max_height(480.0);

        match dialog {
            Dialog::Auth {
                pending,
                checking,
                error,
            } => {
                let body = if pending.is_some() {
                    fl!("auth-body-remove")
                } else {
                    fl!("auth-body")
                };
                let input: Element<'_, Message> =
                    widget::secure_input(fl!("auth-placeholder"), &self.password, None, true)
                        .on_input(Message::PasswordChanged)
                        .on_submit(|_| Message::SubmitPassword)
                        .into();
                window = window.title(fl!("auth-title")).body(body).control(input);
                if let Some(error) = error {
                    window = window.control(text::caption(error.clone()));
                }
                if *checking {
                    window = window.control(text::caption(fl!("auth-checking")));
                } else {
                    window = window
                        .primary_action(
                            button::suggested(fl!("auth-continue"))
                                .on_press(Message::SubmitPassword),
                        )
                        .secondary_action(
                            button::standard(fl!("auth-skip")).on_press(Message::SkipAuth),
                        );
                }
            }
            Dialog::QuickConfirm { app, dont_ask } => {
                let dont_ask: Element<'_, Message> = widget::checkbox(*dont_ask)
                    .label(fl!("remove-dont-ask"))
                    .on_toggle(Message::ToggleDontAsk)
                    .into();
                window = window
                    .body(fl!("remove-quick-body", name = app.name.clone()))
                    .control(dont_ask)
                    .primary_action(
                        button::destructive(fl!("remove-confirm")).on_press(Message::ConfirmQuick),
                    )
                    .secondary_action(
                        button::standard(fl!("remove-cancel")).on_press(Message::CancelDialog),
                    );
            }
            Dialog::QuickCheck { .. } => {
                window = window.body(fl!("remove-checking")).secondary_action(
                    button::standard(fl!("remove-cancel")).on_press(Message::CancelDialog),
                );
            }
            Dialog::Planning { .. } => {
                window = window.body(fl!("remove-planning")).secondary_action(
                    button::standard(fl!("remove-cancel")).on_press(Message::CancelDialog),
                );
            }
            Dialog::Plan { app, plan } => {
                window = plan_dialog(window, app, plan);
            }
            Dialog::Running => {
                window = window
                    .body(fl!("remove-running"))
                    .control(text::caption(fl!("remove-running-note")))
                    .secondary_action(
                        button::standard(fl!("remove-close")).on_press(Message::CancelDialog),
                    );
            }
            Dialog::Leftovers { items } => {
                let mut list = widget::column![].spacing(2);
                for item in items {
                    list = list.push(text::caption(item.path.clone()));
                }
                window = window
                    .body(fl!("leftovers-title"))
                    .control(text::caption(fl!("leftovers-body")))
                    .control(scrollable(list).height(Length::Fixed(220.0)))
                    .primary_action(
                        button::destructive(fl!("leftovers-trash"))
                            .on_press(Message::TrashLeftovers),
                    )
                    .secondary_action(
                        button::standard(fl!("leftovers-skip")).on_press(Message::CancelDialog),
                    );
            }
            Dialog::Failed { error } => {
                window = window
                    .body(fl!("remove-failed"))
                    .control(text::caption(error.clone()))
                    .primary_action(
                        button::standard(fl!("remove-close")).on_press(Message::CancelDialog),
                    );
            }
            Dialog::LinkSource { app, url, error } => {
                let input: Element<'_, Message> =
                    widget::text_input(fl!("source-url-placeholder"), url)
                        .on_input(Message::SourceUrl)
                        .on_submit(|_| Message::SaveSource)
                        .into();
                window = window
                    .title(fl!("source-title"))
                    .body(fl!("source-help", name = app.name.clone()))
                    .control(input);
                if let Some(error) = error {
                    window = window.control(text::caption(error.clone()));
                }
                window = window
                    .primary_action(
                        button::suggested(fl!("source-save")).on_press(Message::SaveSource),
                    )
                    .secondary_action(
                        button::standard(fl!("remove-cancel")).on_press(Message::CancelDialog),
                    );
            }
            Dialog::Updating { name } => {
                window = window
                    .title(fl!("update-title"))
                    .body(fl!("update-running", name = name.clone()));
            }
            Dialog::UpdateFailed { error } => {
                window = window
                    .title(fl!("update-title"))
                    .body(fl!("update-failed"))
                    .control(text::caption(error.clone()))
                    .primary_action(
                        button::standard(fl!("remove-close")).on_press(Message::CancelDialog),
                    );
            }
            Dialog::LocalAppImage { plan } => {
                let exists = plan.target.exists();
                let path = plan.target.display().to_string();
                window = window
                    .title(if exists {
                        fl!("maint-local-replace-title")
                    } else {
                        fl!("maint-local-title")
                    })
                    .body(if exists {
                        fl!(
                            "maint-local-replace-body",
                            name = plan.name.clone(),
                            path = path
                        )
                    } else {
                        fl!(
                            "maint-local-confirm-body",
                            name = plan.name.clone(),
                            path = path
                        )
                    })
                    .primary_action(
                        button::suggested(if exists {
                            fl!("maint-local-replace")
                        } else {
                            fl!("maint-install")
                        })
                        .on_press(Message::ConfirmLocalAppImage),
                    )
                    .secondary_action(
                        button::standard(fl!("maint-local-cancel")).on_press(Message::CancelDialog),
                    );
            }
        }

        Some(window.into())
    }

    fn maintainer_page(&self) -> Element<'_, Message> {
        let mut tab_row = widget::row![].spacing(6);
        for tab in [Tab::GitHub, Tab::Local, Tab::Hub] {
            let item = if self.tab == tab {
                button::suggested(tab.label()).on_press(Message::SetTab(tab))
            } else {
                button::text(tab.label()).on_press(Message::SetTab(tab))
            };
            tab_row = tab_row.push(item);
        }
        let body = match self.tab {
            Tab::GitHub => self.installer_github(),
            Tab::Local => self.installer_local(),
            Tab::Hub => self.installer_hub(),
        };
        let content = widget::column![tab_row, scrollable(body).height(Length::Fill)]
            .spacing(14)
            .height(Length::Fill);
        container(content.padding(14).width(Length::Fill).height(Length::Fill))
            .class(cosmic::theme::Container::custom(panel_style))
            .into()
    }

    fn installer_github(&self) -> Element<'_, Message> {
        let theme = cosmic::theme::active();
        let mut content = widget::column![].spacing(12);
        let url_input = widget::text_input(fl!("maint-url-placeholder"), &self.maint_url)
            .on_input(Message::MaintUrl)
            .on_submit(|_| Message::LoadRepo)
            .width(Length::Fill);
        let load = if self.maint_working {
            button::standard(fl!("maint-loading"))
        } else {
            button::suggested(fl!("maint-load")).on_press(Message::LoadRepo)
        };
        content = content.push(
            widget::row![url_input, load]
                .spacing(10)
                .align_y(Alignment::Center),
        );
        let mut chips = widget::row![].spacing(6);
        for suggestion in [
            "BuiltByLou/app-manager",
            "obsidianmd/obsidian-releases",
            "localsend/localsend",
        ] {
            chips = chips.push(
                button::link(suggestion).on_press(Message::MaintSuggestion(suggestion.to_owned())),
            );
        }
        content = content.push(chips);
        if !self.maint_status.is_empty() {
            content = content.push(
                text::caption(self.maint_status.clone())
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
        }

        if let Some(release) = &self.maint_release {
            let title = self
                .maint_repo
                .as_ref()
                .map(|repo| format!("{}/{}", repo.owner, repo.name))
                .unwrap_or_else(|| fl!("maint-release"));
            let mut card = widget::column![
                widget::row![
                    widget::icon::from_name("application-x-executable").size(44),
                    widget::column![
                        text::title3(title),
                        text::caption(format!("{} · {}", fl!("maint-release"), release.tag))
                    ]
                    .spacing(2),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                text::caption("Release notes"),
                container(
                    scrollable(text::body(release.notes.clone())).height(Length::Fixed(110.0))
                )
                .padding(10)
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(panel_style)),
            ]
            .spacing(10)
            .width(Length::Fill);

            let mut assets = widget::column![].spacing(6).width(Length::Fill);
            for asset in &self.maint_assets {
                if asset.kind == AssetKind::Other {
                    continue;
                }
                let selected = self.maint_selected_asset == Some(asset.kind);
                let label = format!("{}  ·  {}", asset.name, format_size(asset.size));
                let choice = if selected {
                    button::suggested(label)
                        .width(Length::Fill)
                        .on_press(Message::SelectAsset(asset.kind))
                } else {
                    button::standard(label)
                        .width(Length::Fill)
                        .on_press(Message::SelectAsset(asset.kind))
                };
                assets = assets.push(choice);
            }
            if self.maint_assets.is_empty() {
                assets = assets.push(text::body(fl!("maint-no-assets")));
            }
            card = card.push(assets);
            let install: Element<'_, Message> = if self.maint_working {
                button::suggested(fl!("maint-loading"))
                    .width(Length::Fill)
                    .into()
            } else if let Some(kind) = self.maint_selected_asset {
                button::suggested(fl!("maint-install"))
                    .width(Length::Fill)
                    .on_press(Message::InstallAsset(kind))
                    .into()
            } else {
                button::suggested(fl!("maint-install"))
                    .width(Length::Fill)
                    .into()
            };
            card = card.push(install);
            content = content.push(
                container(card.padding(16).width(Length::Fill))
                    .class(cosmic::theme::Container::custom(panel_style)),
            );
        }
        content.into()
    }

    fn installer_local(&self) -> Element<'_, Message> {
        let theme = cosmic::theme::active();
        let mut content = widget::column![].spacing(12).width(Length::Fill);

        let browse: Element<'_, Message> = if self.local_busy {
            button::suggested(fl!("browse-disk")).into()
        } else {
            button::suggested(fl!("browse-disk"))
                .on_press(Message::ChooseLocalAppImage)
                .into()
        };
        let drop_zone = widget::column![
            widget::icon::from_name("document-save-symbolic").size(36),
            text::title3(fl!("drop-title")),
            text::caption(fl!("drop-hint")).class(cosmic::theme::Text::Color(muted_ink(&theme))),
            browse,
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .width(Length::Fill);
        content = content.push(
            container(drop_zone.padding(24).width(Length::Fill))
                .class(cosmic::theme::Container::custom(drop_zone_style)),
        );

        if !self.local_status.is_empty() {
            content = content.push(
                text::caption(self.local_status.clone())
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
        }

        let mut recent = widget::column![
            text::caption(fl!("recent-downloads"))
                .class(cosmic::theme::Text::Color(muted_ink(&theme))),
        ]
        .spacing(4)
        .width(Length::Fill);
        if self.recent_local.is_empty() {
            recent = recent.push(text::caption(fl!("no-recent-downloads")));
        } else {
            for path in self.recent_local.iter().take(6) {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                recent = recent.push(
                    button::text(name)
                        .width(Length::Fill)
                        .on_press(Message::SelectLocalFile(path.clone())),
                );
            }
        }
        content = content.push(
            container(recent.padding(12).width(Length::Fill))
                .class(cosmic::theme::Container::custom(panel_style)),
        );

        if let Some(plan) = &self.local_plan {
            let meta = widget::row![
                meta_cell(fl!("detail-package"), text::body(plan.name.clone()).into()),
                meta_cell(
                    fl!("detail-version"),
                    text::body(plan.version.clone().unwrap_or_else(|| "—".to_owned())).into()
                ),
            ]
            .spacing(8);
            let meta2 = widget::row![
                meta_cell(
                    fl!("local-kind"),
                    text::body(plan.kind.label().to_owned()).into()
                ),
                meta_cell(fl!("local-arch"), text::body(plan.arch.clone()).into()),
            ]
            .spacing(8);
            let mut card = widget::column![
                widget::row![
                    text::title3(plan.name.clone()),
                    widget::Space::new().width(Length::Fill),
                    source_badge(fl!("tag-local").as_str()),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                meta,
                meta2,
                widget::row![
                    meta_cell(
                        fl!("detail-size"),
                        text::body(format_size(plan.size)).into()
                    ),
                    meta_cell(fl!("detail-source"), text::body(fl!("tag-local")).into()),
                ]
                .spacing(8),
            ]
            .spacing(8)
            .width(Length::Fill);
            if let Some(description) = &plan.description {
                card = card.push(text::body(description.clone()));
            }
            card = card.push(
                text::caption(format!("File: {}", plan.file_name()))
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
            if let Some(appimage) = &plan.appimage {
                card = card.push(
                    text::caption(format!("Target: {}", appimage.target.display()))
                        .class(cosmic::theme::Text::Color(muted_ink(&theme))),
                );
            }
            let actions = widget::row![
                if self.local_busy || !plan.kind.installable() {
                    button::suggested(fl!("install-from-disk")).width(Length::Fill)
                } else {
                    button::suggested(fl!("install-from-disk"))
                        .width(Length::Fill)
                        .on_press(Message::ConfirmLocalPlan)
                },
                button::standard(fl!("cancel")).on_press(Message::DismissLocalPlan),
            ]
            .spacing(8);
            card = card.push(actions);
            content = content.push(
                container(card.padding(16).width(Length::Fill))
                    .class(cosmic::theme::Container::custom(panel_style)),
            );
        } else {
            content = content.push(
                text::caption(fl!("maint-local-caption"))
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
        }
        content.into()
    }

    fn installer_hub(&self) -> Element<'_, Message> {
        let theme = cosmic::theme::active();
        let mut content = widget::column![].spacing(12).width(Length::Fill);
        let input = widget::text_input("Search Flathub or APT…", &self.hub_query)
            .on_input(Message::HubQuery)
            .on_submit(|_| Message::HubSearch)
            .leading_icon(
                widget::icon::from_name("system-search-symbolic")
                    .size(16)
                    .into(),
            )
            .width(Length::Fill);
        let search: Element<'_, Message> = if self.hub_searching {
            button::standard("Searching…").into()
        } else {
            button::suggested("Search")
                .on_press(Message::HubSearch)
                .into()
        };
        content = content.push(
            widget::row![input, search]
                .spacing(10)
                .align_y(Alignment::Center),
        );
        if self.hub_searching {
            content = content.push(
                text::caption("Searching Flathub and APT…")
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
        }
        if let Some(error) = &self.hub_error {
            content = content.push(
                text::caption(error.clone()).class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
        }
        if self.hub_results.is_empty() && !self.hub_searching && !self.hub_query.trim().is_empty() {
            content = content.push(text::body("No matching apps found."));
        }
        if self.hub_results.is_empty() && self.hub_query.trim().is_empty() {
            content = content.push(
                text::body(
                    "Search Flathub or APT for an app to install. Try gimp, vlc or obsidian.",
                )
                .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
        }
        for (index, result) in self.hub_results.iter().enumerate() {
            let mut meta = format!("{}", result.source.label());
            if let Some(version) = &result.version {
                meta.push_str(&format!(" · {version}"));
            }
            let install: Element<'_, Message> = if self.hub_installing == Some(index) {
                button::standard("Installing…").into()
            } else if self.hub_installing.is_some() {
                button::standard("Install").into()
            } else {
                button::suggested("Install")
                    .on_press(Message::InstallHub(index))
                    .into()
            };
            let card = widget::column![
                widget::row![
                    text::title3(result.name.clone()),
                    widget::Space::new().width(Length::Fill),
                    source_badge(result.source.label()),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text::body(result.description.clone())
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
                widget::row![
                    text::caption(format!("{} · {}", meta, result.id))
                        .font(Font::MONOSPACE)
                        .size(11)
                        .class(cosmic::theme::Text::Color(muted_ink(&theme))),
                    widget::Space::new().width(Length::Fill),
                    install,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .width(Length::Fill);
            content = content.push(
                container(card.padding(14).width(Length::Fill))
                    .class(cosmic::theme::Container::custom(panel_style)),
            );
        }
        content.into()
    }

    fn detail(&self, index: usize, app: &InstalledApp) -> Element<'_, Message> {
        let theme = cosmic::theme::active();
        let managed = self.registry.get(&app.id);
        let tag = source_tag(app, managed.is_some());
        let locked = app.protected || app.kind == InstallKind::System;
        let mut main = widget::column![].spacing(12).width(Length::Fill);
        main = main.push(self.pane_header(fl!("details")));

        let icon_name = app
            .icon
            .clone()
            .unwrap_or_else(|| "application-x-executable".to_owned());
        let icon: Element<'_, Message> = container(widget::icon::from_name(icon_name).size(56))
            .width(56)
            .height(56)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .class(cosmic::theme::Container::custom(panel_style))
            .into();
        let description = app
            .description
            .clone()
            .unwrap_or_else(|| format!("{} · {}", origin_label(app.origin), app.name));
        main = main.push(
            widget::row![
                icon,
                widget::column![
                    text::title2(app.name.clone()),
                    text::caption(description).class(cosmic::theme::Text::Color(muted_ink(&theme))),
                ]
                .spacing(3)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );

        let kind_tag = match app.kind {
            InstallKind::User => fl!("tag-user"),
            InstallKind::PreInstalled => fl!("tag-preinstalled"),
            InstallKind::System => fl!("tag-system"),
        };
        let source_label = match tag {
            SourceTag::GitHub => fl!("tag-github"),
            SourceTag::Local => fl!("tag-local"),
            SourceTag::Hub => fl!("tag-hub"),
            SourceTag::System => fl!("tag-system"),
        };
        let mut badges =
            widget::row![kind_badge(&kind_tag, app.kind), source_badge(&source_label)].spacing(6);
        if locked {
            badges = badges.push(container(text("🔒 System").size(11)).padding([2, 7]).class(
                cosmic::theme::Container::custom(|theme| {
                    badge_style(theme, (0.937, 0.267, 0.267), (0.984, 0.443, 0.443))
                }),
            ));
        }
        main = main.push(badges);

        if locked {
            main = main.push(
                container(
                    widget::row![
                        widget::icon::from_name("changes-prevent-symbolic").size(18),
                        text::caption(fl!("core-warning")),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(10)
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(danger_banner_style)),
            );
        }

        let check = self.updates.get(&app.id);
        let available = check
            .and_then(|check| check.latest.as_deref())
            .map(|latest| version::display(latest).to_owned())
            .unwrap_or_else(|| "—".to_owned());
        main = main.push(
            widget::row![
                meta_cell(
                    fl!("detail-version"),
                    text::body(version_label(app)).font(Font::MONOSPACE).into()
                ),
                meta_cell(
                    fl!("detail-available"),
                    text::body(available).font(Font::MONOSPACE).into()
                ),
            ]
            .spacing(8),
        );

        let source_value: Element<'_, Message> = if let Some(managed) = managed {
            widget::row![
                text(managed.repo.clone())
                    .font(Font::MONOSPACE)
                    .size(12)
                    .class(cosmic::theme::Text::Color(ink(&theme))),
                widget::Space::new().width(Length::Fill),
                button::icon(widget::icon::from_name("edit-copy-symbolic").size(14))
                    .on_press(Message::CopySource(managed.repo.clone())),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        } else if let Some(package) = &app.package {
            text(package.clone())
                .font(Font::MONOSPACE)
                .size(12)
                .class(cosmic::theme::Text::Color(ink(&theme)))
                .into()
        } else {
            text(match tag {
                SourceTag::Hub => fl!("source-hub"),
                _ => fl!("source-not-linked"),
            })
            .size(12)
            .into()
        };
        main = main.push(meta_cell(fl!("detail-source"), source_value));

        let format_and_size = format!(
            "{} · {}",
            origin_label(app.origin).to_uppercase(),
            format_size(app.size_bytes)
        );
        main = main.push(
            widget::row![
                meta_cell(
                    "Package format & size".to_owned(),
                    text::body(format_and_size).font(Font::MONOSPACE).into()
                ),
                meta_cell(
                    fl!("detail-status"),
                    text::body(if locked {
                        fl!("status-protected")
                    } else {
                        fl!("status-removable")
                    })
                    .into()
                ),
            ]
            .spacing(8),
        );

        if let Some(check) = check {
            main = main.push(
                text::caption(format!(
                    "{}: {}",
                    fl!("detail-update"),
                    update_status_label(check)
                ))
                .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
            if let (Some(latest), Some(managed)) = (&check.latest, managed)
                && let Ok(repo) = Repo::parse(&managed.repo)
            {
                main = main.push(
                    button::link(fl!("release-notes"))
                        .on_press(Message::OpenUrl(repo.release_url(latest))),
                );
            }
            if let Some(error) = &check.error {
                main = main.push(
                    text::caption(error.clone())
                        .class(cosmic::theme::Text::Color(muted_ink(&theme))),
                );
            }
        }

        let mut footer = widget::column![].spacing(8).width(Length::Fill);
        footer = footer.push(
            button::suggested(fl!("launch"))
                .width(Length::Fill)
                .on_press(Message::LaunchApp(index)),
        );

        if let Some(check) = check
            && check.asset.is_some()
            && is_newer(
                app.version.as_deref(),
                check.latest.as_deref().unwrap_or(""),
            )
        {
            footer = footer.push(
                button::standard(fl!("update-apply"))
                    .width(Length::Fill)
                    .on_press(Message::ApplyUpdate(index)),
            );
        }

        match (tag, managed) {
            (SourceTag::Hub, _) => {
                footer = footer.push(
                    text::caption(fl!("source-hub-note"))
                        .class(cosmic::theme::Text::Color(muted_ink(&theme))),
                );
            }
            (SourceTag::GitHub, Some(managed)) => {
                let mut source_actions = widget::row![].spacing(6).align_y(Alignment::Center);
                source_actions = source_actions.push(button::link(managed.repo.clone()).on_press(
                    Message::OpenUrl(format!("https://github.com/{}", managed.repo)),
                ));
                source_actions = source_actions
                    .push(button::text(fl!("source-edit")).on_press(Message::LinkSource(index)));
                if self.is_checking(&app.id) {
                    source_actions = source_actions.push(button::standard(fl!("update-checking")));
                } else {
                    source_actions = source_actions
                        .push(button::text(fl!("update-check")).on_press(Message::CheckApp(index)));
                }
                footer = footer.push(source_actions);
            }
            _ => {
                footer = footer.push(
                    text::caption(fl!("source-local-note"))
                        .class(cosmic::theme::Text::Color(muted_ink(&theme))),
                );
                footer = footer.push(
                    button::standard(fl!("source-link")).on_press(Message::LinkSource(index)),
                );
            }
        }

        if locked {
            footer = footer
                .push(button::destructive(format!("🔒 {}", fl!("remove-app"))).width(Length::Fill));
            footer = footer.push(
                text::caption(fl!("remove-blocked"))
                    .class(cosmic::theme::Text::Color(muted_ink(&theme))),
            );
        } else if self.detail_remove_prompt {
            let prompt = widget::column![
                text::body(fl!(
                    "remove-prompt",
                    name = app.name.clone(),
                    size = format_size(app.size_bytes)
                )),
                widget::row![
                    button::destructive(fl!("confirm-remove"))
                        .on_press(Message::StartDetailedRemoval(index)),
                    button::standard(fl!("cancel")).on_press(Message::DetailRemovePrompt(false)),
                ]
                .spacing(8),
            ]
            .spacing(8)
            .width(Length::Fill);
            footer = footer.push(
                container(prompt.padding(10).width(Length::Fill))
                    .class(cosmic::theme::Container::custom(danger_banner_style)),
            );
        } else {
            footer = footer.push(
                button::destructive(fl!("remove-app"))
                    .width(Length::Fill)
                    .on_press(Message::DetailRemovePrompt(true)),
            );
        }
        footer = footer.push(
            widget::checkbox(self.confirm_removals)
                .label(fl!("ask-before-removing"))
                .on_toggle(Message::SetConfirmRemovals),
        );

        let content = widget::column![scrollable(main).height(Length::Fill), footer,]
            .spacing(10)
            .height(Length::Fill);
        container(content)
            .padding(14)
            .width(Length::Fixed(370.0))
            .height(Length::Fill)
            .class(cosmic::theme::Container::custom(inspector_style))
            .into()
    }

    fn pane_header(&self, title: String) -> Element<'_, Message> {
        widget::row![
            container(text::title3(title)).width(Length::Fill),
            button::icon(widget::icon::from_name("window-close-symbolic").size(16))
                .on_press(Message::CloseDetail),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }
}

fn plan_dialog<'a>(
    window: widget::dialog::Dialog<'a, Message>,
    app: &InstalledApp,
    plan: &RemovalPlan,
) -> widget::dialog::Dialog<'a, Message> {
    if let Some(error) = &plan.error {
        return window
            .body(fl!("remove-refused"))
            .control(text::caption(error.clone()))
            .primary_action(button::standard(fl!("remove-close")).on_press(Message::CancelDialog));
    }

    let mut details = widget::column![
        text::caption(fl!("remove-package")),
        text::body(plan.target.clone())
    ]
    .spacing(4);
    if !plan.extra_packages.is_empty() {
        details = details.push(text::caption(fl!("remove-extra")));
        for package in &plan.extra_packages {
            details = details.push(text::caption(package.clone()));
        }
    }
    if !plan.kept_orphans.is_empty() {
        let count = plan.kept_orphans.len() as i64;
        details = details.push(text::caption(fl!("remove-kept", count = count)));
    }
    match plan.origin {
        Origin::Apt => {
            details = details.push(text::caption(fl!("remove-shared-libs")));
        }
        Origin::Flatpak => {
            details = details.push(text::caption(fl!("remove-flatpak-note")));
        }
        Origin::AppImage => {
            details = details.push(text::caption(fl!("remove-appimage-note")));
        }
    }

    window
        .body(fl!("remove-body", name = app.name.clone()))
        .control(scrollable(details).height(Length::Fixed(220.0)))
        .primary_action(button::destructive(fl!("remove-confirm")).on_press(Message::ConfirmPlan))
        .secondary_action(button::standard(fl!("remove-cancel")).on_press(Message::CancelDialog))
}

fn load_inventory() -> Task<Message> {
    Task::perform(async { build_inventory(&RealProbe::new()) }, |apps| {
        cosmic::Action::App(Message::Loaded(apps))
    })
}

fn check_auth() -> Task<Message> {
    Task::perform(
        async {
            // A debug build can authorize from a developer's own environment,
            // so no password is ever written into the source.
            #[cfg(debug_assertions)]
            {
                if let Ok(password) = std::env::var("APPMGR_DEBUG_PASSWORD")
                    && !password.is_empty()
                    && authorize(&password).is_ok()
                {
                    return true;
                }
            }
            is_authorized()
        },
        |authorized| cosmic::Action::App(Message::AuthChecked(authorized)),
    )
}

fn quick_check(app: InstalledApp) -> Task<Message> {
    let id = app.id.clone();
    Task::perform(
        async move {
            let probe = RealProbe::new();
            plan_for(&app, |package| probe.simulate_apt_remove(package))
        },
        move |plan| cosmic::Action::App(Message::QuickChecked { id, plan }),
    )
}

fn detailed_plan(app: InstalledApp) -> Task<Message> {
    let id = app.id.clone();
    Task::perform(
        async move {
            let probe = RealProbe::new();
            plan_for(&app, |package| probe.simulate_apt_remove(package))
        },
        move |plan| cosmic::Action::App(Message::PlanReady { id, plan }),
    )
}

/// Runs the removal off the UI thread. `sudo` and `gio` may wait on disk, so
/// the app must stay responsive. History and leftover detection happen there
/// too: both touch the disk and have no business on the UI thread.
fn remove_app(app: InstalledApp) -> Task<Message> {
    Task::perform(
        async move {
            let (sender, receiver) = cosmic::iced::futures::channel::oneshot::channel();
            let thread_app = app.clone();
            std::thread::spawn(move || {
                let result = run_removal(&thread_app).map(|()| {
                    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
                    append_history(
                        &home,
                        &thread_app.name,
                        &format!("{:?}", thread_app.origin),
                        "removed",
                    );
                    find_leftovers(&thread_app, &home)
                });
                let _ = sender.send(result);
            });
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("the removal stopped unexpectedly".to_owned()));
            (app, result)
        },
        |(app, result)| cosmic::Action::App(Message::Removed { app, result }),
    )
}

/// sudo says this when its timestamp is gone, so the app can ask again.
fn needs_password(error: &str) -> bool {
    error.to_lowercase().contains("password is required")
}

/// Overwrites the password buffer before releasing it.
fn wipe(mut text: String) {
    unsafe {
        text.as_mut_vec().fill(0);
    }
    text.clear();
}

fn meta_cell<'a>(label: String, value: Element<'a, Message>) -> Element<'a, Message> {
    container(
        widget::column![
            text::caption(label).class(cosmic::theme::Text::Color(muted_ink(
                &cosmic::theme::active()
            ))),
            value,
        ]
        .spacing(4)
        .width(Length::Fill),
    )
    .padding(10)
    .width(Length::Fill)
    .class(cosmic::theme::Container::custom(panel_style))
    .into()
}

fn danger_banner_style(theme: &cosmic::Theme) -> container::Style {
    let (bg, border) = if is_dark(theme) {
        ((0.937, 0.267, 0.267, 0.12), (0.973, 0.443, 0.443, 0.35))
    } else {
        ((0.937, 0.267, 0.267, 0.09), (0.725, 0.109, 0.109, 0.30))
    };
    container::Style {
        background: Some(Background::Color(Color::from_rgba(bg.0, bg.1, bg.2, bg.3))),
        border: Border {
            color: Color::from_rgba(border.0, border.1, border.2, border.3),
            width: 1.0,
            radius: 10.0.into(),
        },
        text_color: Some(ink(theme)),
        ..Default::default()
    }
}

fn drop_zone_style(theme: &cosmic::Theme) -> container::Style {
    let accent_color = accent(theme);
    container::Style {
        background: Some(Background::Color(surface(theme, 0.05))),
        border: Border {
            color: Color {
                a: 0.45,
                ..accent_color
            },
            width: 1.5,
            radius: 12.0.into(),
        },
        text_color: Some(ink(theme)),
        ..Default::default()
    }
}

/// One app row with its three-dot menu. The row itself is not clickable:
/// details open from the menu, so removing stays a deliberate action.
///
/// The subtitle and the icon arrive precomputed and the row is identified by
/// its index, so a redraw neither formats texts nor clones ids.
/// Everything a row needs beyond the app itself, resolved once per inventory
/// load so a redraw does not format text or look anything up.
struct RowView<'a> {
    subtitle: &'a str,
    kind: InstallKind,
    kind_tag: &'a str,
    source_tag: &'a str,
    icon: widget::icon::Handle,
    selected: bool,
    menu_open: bool,
    /// The version waiting upstream, when there is one.
    update_latest: Option<&'a str>,
}

fn kind_badge(label: &str, kind: InstallKind) -> Element<'static, Message> {
    let class = match kind {
        InstallKind::User => cosmic::theme::Container::custom(|theme| {
            badge_style(theme, (0.231, 0.510, 0.965), (0.376, 0.647, 0.980))
        }),
        InstallKind::PreInstalled => cosmic::theme::Container::custom(|theme| {
            badge_style(theme, (0.961, 0.620, 0.043), (0.984, 0.749, 0.141))
        }),
        InstallKind::System => cosmic::theme::Container::custom(|theme| {
            badge_style(theme, (0.937, 0.267, 0.267), (0.973, 0.443, 0.443))
        }),
    };
    container(text(label.to_owned()).size(11))
        .padding([2, 7])
        .class(class)
        .into()
}

fn source_badge(label: &str) -> Element<'static, Message> {
    container(text(label.to_owned()).size(11))
        .padding([2, 7])
        .class(cosmic::theme::Container::custom(neutral_badge_style))
        .into()
}

fn app_row<'a>(app: &'a InstalledApp, view: RowView<'a>, index: usize) -> Element<'a, Message> {
    let RowView {
        subtitle,
        kind,
        kind_tag,
        source_tag,
        icon,
        selected,
        menu_open,
        update_latest,
    } = view;
    let theme = cosmic::theme::active();
    let dimmed = app.protected || app.kind == InstallKind::System;
    let icon: Element<'a, Message> = container(widget::icon::icon(icon).size(24))
        .padding(7)
        .class(cosmic::theme::Container::custom(|theme| container::Style {
            background: Some(Background::Color(surface(theme, 0.08))),
            border: Border {
                radius: 10.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }))
        .into();

    let title = text(app.name.as_str()).size(14);
    let subtitle = text(subtitle)
        .size(11)
        .font(Font::MONOSPACE)
        .class(cosmic::theme::Text::Color(muted_ink(&theme)));
    let tags = widget::row![kind_badge(kind_tag, kind), source_badge(source_tag)]
        .spacing(4)
        .align_y(Alignment::Center);

    let labels = widget::column![title, subtitle, tags]
        .spacing(3)
        .width(Length::Fill);

    let mut row = widget::row![icon, labels]
        .spacing(12)
        .align_y(Alignment::Center);
    if app.protected {
        row = row.push(widget::icon::from_name("changes-prevent-symbolic").size(16));
    } else if let Some(latest) = update_latest {
        row = row.push(
            container(text::caption(format!(
                "{} · {}",
                fl!("update-badge"),
                version::display(latest)
            )))
            .padding([3, 8])
            .class(cosmic::theme::Container::custom(|theme| {
                badge_style(theme, (0.231, 0.510, 0.965), (0.376, 0.647, 0.980))
            })),
        );
    } else {
        let dot: Element<'a, Message> = container(widget::Space::new().width(8).height(8))
            .class(cosmic::theme::Container::custom(|_| container::Style {
                background: Some(Background::Color(Color::from_rgb(0.133, 0.773, 0.369))),
                border: Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }))
            .into();
        row = row.push(dot);
    }

    let menu_icon = button::icon(widget::icon::from_name("open-menu-symbolic").size(16))
        .on_press(Message::OpenMenu(index));
    let menu_button: Element<'a, Message> = if menu_open {
        widget::popover(menu_icon)
            .popup(menu_popup(app, index))
            .position(widget::popover::Position::Bottom)
            .on_close(Message::CloseMenu)
            .into()
    } else {
        menu_icon.into()
    };
    row = row.push(menu_button);

    let row: Element<'a, Message> = container(row)
        .padding([8, 10])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |theme| {
            row_style(theme, selected, dimmed)
        }))
        .into();

    // Clicking the row opens its details. The three-dot menu sits inside this
    // area and handles its own clicks first, so removal stays deliberate.
    widget::mouse_area(row)
        .on_press(Message::OpenDetails(index))
        .into()
}

fn menu_popup<'a>(app: &'a InstalledApp, index: usize) -> Element<'a, Message> {
    let details: Element<'a, Message> = button::text(fl!("details"))
        .on_press(Message::OpenDetails(index))
        .into();

    let mut menu = widget::column![details]
        .spacing(4)
        .width(Length::Fixed(220.0));
    if app.protected {
        menu = menu.push(text::caption(fl!("remove-blocked")));
    } else {
        let remove: Element<'a, Message> = button::destructive(fl!("remove"))
            .on_press(Message::StartQuickRemoval(index))
            .into();
        menu = menu.push(remove);
    }

    container(menu)
        .padding(6)
        .class(cosmic::theme::Container::Dropdown)
        .into()
}

/// The one line every row shows under the app name.
fn subtitle(app: &InstalledApp) -> String {
    format!(
        "{} · {} · {}",
        origin_label(app.origin),
        version_label(app),
        format_size(app.size_bytes),
    )
}

/// Resolves an app's icon once, instead of on every redraw.
fn app_icon(app: &InstalledApp) -> widget::icon::Handle {
    match app.icon.as_deref() {
        Some(value) if value.contains('/') && std::path::Path::new(value).is_file() => {
            widget::icon::from_path(std::path::PathBuf::from(value))
        }
        Some(value) if !value.is_empty() => widget::icon::from_name(value).handle(),
        _ => widget::icon::from_name("application-x-executable").handle(),
    }
}

fn origin_label(origin: Origin) -> String {
    match origin {
        Origin::Apt => fl!("origin-apt"),
        Origin::Flatpak => fl!("origin-flatpak"),
        Origin::AppImage => fl!("origin-appimage"),
    }
}

/// Collapses an error into one short line, so the note above the list stays a
/// note instead of a stack of curl output.
fn shorten(text: &str, max: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max {
        return single;
    }
    let mut cut: String = single.chars().take(max).collect();
    cut.push('…');
    cut
}

fn version_label(app: &InstalledApp) -> String {
    app.version
        .as_deref()
        .map(version::display)
        .map(str::to_owned)
        .unwrap_or_else(|| fl!("unknown-version"))
}

fn managed_kind(origin: Origin) -> AssetKind {
    match origin {
        Origin::Apt => AssetKind::Deb,
        Origin::Flatpak => AssetKind::Flatpak,
        Origin::AppImage => AssetKind::AppImage,
    }
}

fn appimage_path(app: &InstalledApp) -> Option<String> {
    if app.origin == Origin::AppImage {
        app.id.strip_prefix("appimage:").map(str::to_owned)
    } else {
        None
    }
}

fn update_status_label(check: &UpdateCheck) -> String {
    match check.status {
        UpdateStatus::Unknown => fl!("update-unknown"),
        UpdateStatus::UpToDate => fl!("update-up-to-date"),
        UpdateStatus::Available => fl!("update-available"),
        UpdateStatus::Failed => fl!("update-check-failed-short"),
    }
}

fn home_dir() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
}

fn theme_for(mode: prefs::ThemeMode) -> cosmic::Theme {
    match mode {
        prefs::ThemeMode::Dark => cosmic::Theme::dark(),
        prefs::ThemeMode::Light => cosmic::Theme::light(),
    }
}

fn focus_search() -> Task<Message> {
    cosmic::widget::text_input::focus::<Message>(widget::Id::new(SEARCH_INPUT_ID))
        .map(cosmic::Action::App)
}

fn install_local_plan(plan: local::LocalPlan) -> Result<String, String> {
    match plan.kind {
        local::LocalKind::Deb => {
            install_deb(&plan.path)?;
            Ok(format!("Installed {} from disk", plan.name))
        }
        local::LocalKind::Flatpak => {
            let id = install_flatpak(&plan.path)?;
            Ok(format!("Installed {id} from disk"))
        }
        local::LocalKind::FlatpakRef => {
            install_flatpak_ref(&plan.path)?;
            Ok(format!("Installed {} from disk", plan.name))
        }
        local::LocalKind::AppImage => {
            Err("AppImage files are installed through the launcher flow.".to_owned())
        }
        local::LocalKind::Archive => Err("Archives cannot be installed directly.".to_owned()),
    }
}

fn install_hub(result: local::HubResult) -> Result<String, String> {
    match result.source {
        local::HubSource::Apt => {
            install_apt_package(&result.id)?;
            Ok(format!("Installed {}", result.name))
        }
        local::HubSource::Flathub => {
            install_flatpak_id(&result.id)?;
            Ok(format!("Installed {}", result.name))
        }
    }
}

fn launch_app(app: &InstalledApp) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let command = if let Some(exec) = app.exec.as_deref().filter(|exec| !exec.trim().is_empty()) {
        let cleaned = exec
            .split_whitespace()
            .filter(|word| !(word.len() == 2 && word.starts_with('%')))
            .collect::<Vec<_>>()
            .join(" ");
        if cleaned.trim().is_empty() {
            return Err(format!("No launch command for {}.", app.name));
        }
        Command::new("sh")
            .arg("-c")
            .arg(cleaned)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else if let Some(path) = appimage_path(app) {
        Command::new(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else {
        return Err(format!("No launch command for {}.", app.name));
    };
    command
        .map(|_| ())
        .map_err(|error| format!("Could not launch {}: {error}", app.name))
}

fn copy_to_clipboard(value: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    for (program, args) in [
        ("wl-copy", Vec::<&str>::new()),
        ("xclip", vec!["-selection", "clipboard"]),
        ("xsel", vec!["--clipboard", "--input"]),
    ] {
        let Ok(mut child) = Command::new(program)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(value.as_bytes());
        }
        if child.wait().map(|status| status.success()).unwrap_or(false) {
            return Ok(());
        }
    }
    Err("no clipboard helper is available".to_owned())
}

/// Checks every registered source, in order. A failed repository is reported
/// for that app only; the rest still get checked.
fn check_updates(entries: Vec<(String, ManagedApp)>) -> Task<Message> {
    Task::perform(
        async move {
            entries
                .into_iter()
                .map(|(id, managed)| (id, check_entry(&managed)))
                .collect::<Vec<_>>()
        },
        |results| cosmic::Action::App(Message::UpdatesChecked(results)),
    )
}

fn check_entry(managed: &ManagedApp) -> UpdateCheck {
    let installed =
        (!managed.installed_version.is_empty()).then_some(managed.installed_version.as_str());
    let Some(kind) = AssetKind::parse(&managed.format) else {
        return UpdateCheck::failed(installed, "unknown install format".to_owned());
    };
    let repo = match Repo::parse(&managed.repo) {
        Ok(repo) => repo,
        Err(error) => return UpdateCheck::failed(installed, error),
    };
    let release = match fetch_latest(&repo).and_then(|json| Release::parse_json(&json)) {
        Ok(release) => release,
        Err(error) => return UpdateCheck::failed(installed, error),
    };
    let previous = (!managed.asset.is_empty()).then_some(managed.asset.as_str());
    evaluate(installed, &release, &kind, previous)
}

/// Downloads and installs a release asset, and records where it came from.
/// A stable GitHub destination may only be replaced when the registry says
/// this repository already owns it. A local AppImage at the same path is not
/// ours to overwrite.
fn github_destination_is_free(registry: &Registry, repo: &Repo, target: &std::path::Path) -> bool {
    if !target.exists() {
        return true;
    }
    let id = format!("appimage:{}", target.display());
    registry
        .get(&id)
        .is_some_and(|managed| managed.repo == repo.slug())
}

fn install_asset(repo: &Repo, release: &Release, asset: &Asset) -> Result<String, String> {
    let destination = cache_dir().join(&asset.name);
    let mut registry = Registry::load();
    if asset.kind == AssetKind::AppImage {
        let target = stable_appimage_path(&repo.name);
        if !github_destination_is_free(&registry, repo, &target) {
            return Err(format!(
                "{} already exists and is not managed by this repository",
                target.display()
            ));
        }
    }
    let outcome = (|| -> Result<(String, ManagedApp), String> {
        download(&asset.url, &destination)?;
        let (id, package, path) = match asset.kind {
            AssetKind::Deb => {
                let package = deb_package_name(&destination)?;
                install_deb(&destination)?;
                (format!("apt:{package}"), Some(package), None)
            }
            AssetKind::AppImage => {
                let target = stable_appimage_path(&repo.name);
                install_appimage(&destination, &target)?;
                (
                    format!("appimage:{}", target.display()),
                    None,
                    Some(target.display().to_string()),
                )
            }
            AssetKind::Flatpak => {
                let package = install_flatpak(&destination)?;
                (format!("flatpak:{package}"), Some(package), None)
            }
            AssetKind::Other => return Err("this asset cannot be installed".to_owned()),
        };
        let managed = ManagedApp {
            repo: repo.slug(),
            format: asset.kind.as_str().to_owned(),
            asset: asset.name.clone(),
            installed_version: release.tag.clone(),
            package,
            path,
        };
        Ok((id, managed))
    })();
    // The download is only a means to install; do not leave a second copy.
    let _ = std::fs::remove_file(&destination);
    let (id, managed) = outcome?;

    registry.insert(id, managed);
    let note = match registry.save() {
        Ok(()) => String::new(),
        Err(error) => format!(" (the source could not be saved: {error})"),
    };
    Ok(format!("Installed {}{note}", asset.name))
}

/// Applies an update in place, keeping user data and the same install format.
fn update_app(
    app: InstalledApp,
    managed: ManagedApp,
    asset: Asset,
    latest: String,
) -> Task<Message> {
    Task::perform(
        async move { apply_update(&app, &managed, &asset, &latest) },
        |result| cosmic::Action::App(Message::Updated { result }),
    )
}

fn apply_update(
    app: &InstalledApp,
    managed: &ManagedApp,
    asset: &Asset,
    latest: &str,
) -> Result<UpdateDone, String> {
    let repo = Repo::parse(&managed.repo)?;
    let destination = cache_dir().join(&asset.name);
    let outcome = (|| -> Result<(String, ManagedApp), String> {
        download(&asset.url, &destination)?;
        let (new_id, package, path) = match asset.kind {
            AssetKind::Deb => {
                let package = deb_package_name(&destination)?;
                if let Some(previous) = &managed.package
                    && previous != &package
                {
                    return Err(format!(
                        "the package name changed from {previous} to {package}; update it by hand"
                    ));
                }
                install_deb(&destination)?;
                (format!("apt:{package}"), Some(package), None)
            }
            AssetKind::AppImage => {
                let target = stable_appimage_path(&repo.name);
                install_appimage(&destination, &target)?;
                (
                    format!("appimage:{}", target.display()),
                    None,
                    Some(target.display().to_string()),
                )
            }
            AssetKind::Flatpak => {
                let package = install_flatpak(&destination)?;
                (format!("flatpak:{package}"), Some(package), None)
            }
            AssetKind::Other => return Err("this asset cannot be installed".to_owned()),
        };
        let mut next = managed.clone();
        next.asset = asset.name.clone();
        next.installed_version = latest.to_owned();
        next.package = package;
        next.path = path;
        Ok((new_id, next))
    })();
    let _ = std::fs::remove_file(&destination);
    let (new_id, next) = outcome?;

    // Only after the new AppImage is in place does the old integration go to
    // the trash. If anything failed above, the previous app is untouched.
    if asset.kind == AssetKind::AppImage {
        let old_path = managed
            .path
            .clone()
            .or_else(|| app.id.strip_prefix("appimage:").map(str::to_owned));
        if let Some(old_path) = old_path
            && next.path.as_deref() != Some(old_path.as_str())
        {
            let paths: Vec<String> =
                appimage_integration_paths(std::path::Path::new(&old_path), &home_dir())
                    .into_iter()
                    .filter(|path| path.exists())
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect();
            let _ = trash_paths(&paths);
        }
    }

    let mut registry = Registry::load();
    if new_id != app.id {
        registry.remove(&app.id);
    }
    registry.insert(new_id.clone(), next);
    let note = match registry.save() {
        Ok(()) => String::new(),
        Err(error) => format!(" (the source could not be saved: {error})"),
    };
    append_history(&home_dir(), &app.name, "GitHub", "updated");

    Ok(UpdateDone {
        old_id: app.id.clone(),
        new_id,
        latest: latest.to_owned(),
        message: format!("Updated {} to {}{note}", app.name, version::display(latest)),
    })
}
