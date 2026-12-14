//! Local AppImage installs: read the desktop entry and icon an AppImage
//! carries, then integrate it for the current user.

use std::path::Path;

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
