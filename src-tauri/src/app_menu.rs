//! The menu bar on macOS, in Spanish: Cúmulo, Edición, Visualización,
//! Ventana and Ayuda. Windows and Linux keep no menu bar (as with Tauri's
//! default, which only makes one for macOS).
//!
//! Most items are AppKit's own (`Native`): they act by themselves and keep
//! their system keys. «Salir de Cúmulo» is `terminate:`, as ⌘Q was with
//! Tauri's default menu, so quitting still ends in `RunEvent::Exit`, where
//! lib.rs stops the queue and the CLI's runs. «Edición» is what lets the text
//! fields cut, copy and paste with the keyboard.
//!
//! The app's own items (`Item`) go to the front as a `menu` event with their
//! id (`runMenuCommand` in main.ts). Their keys reach WKWebView first, and the
//! menu only gets a key the page didn't take (`preventDefault`): the front
//! takes those it handles itself (⌘, ⌥⌘L, and ⌘+ ⌘− ⌘0 for Tauri's zoom) and
//! leaves the menu the rest (⌃⌘S, ⌃⌘F…), so nothing runs twice.

// Without a menu bar (Windows, Linux) only the command and the tests use it.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use tauri::menu::{HELP_SUBMENU_ID, WINDOW_SUBMENU_ID};
use tauri::{AppHandle, Emitter, Runtime};

/// The event the front listens to for the app's items.
pub const MENU_EVENT: &str = "menu";

/// The items that are the front's: `MENU_COMMANDS` in main.ts.
pub const FRONT_COMMANDS: [&str; 6] = [
    "settings",
    "toggle-sidebar",
    "toggle-activity",
    "zoom-in",
    "zoom-out",
    "zoom-reset",
];

const HELP_ID: &str = "help-github";
const HELP_URL: &str = "https://github.com/dcarnicer/o2cloud-app";

/// AppKit's items: their action and key are the system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Native {
    About,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Fullscreen,
    CloseWindow,
    Minimize,
    Zoom,
    BringAllToFront,
}

impl Native {
    /// Its key, as muda gives it (`PredefinedMenuItemType::accelerator`), to
    /// check that the app's own don't take one of them.
    #[cfg(test)]
    fn accelerator(self) -> Option<&'static str> {
        match self {
            Native::Hide => Some("Cmd+H"),
            Native::HideOthers => Some("Alt+Cmd+H"),
            Native::Quit => Some("Cmd+Q"),
            Native::Undo => Some("Cmd+Z"),
            Native::Redo => Some("Shift+Cmd+Z"),
            Native::Cut => Some("Cmd+X"),
            Native::Copy => Some("Cmd+C"),
            Native::Paste => Some("Cmd+V"),
            Native::SelectAll => Some("Cmd+A"),
            Native::Fullscreen => Some("Ctrl+Cmd+F"),
            Native::CloseWindow => Some("Cmd+W"),
            Native::Minimize => Some("Cmd+M"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Entry {
    /// One of AppKit's, with its Spanish title.
    Native(Native, &'static str),
    /// The app's: id, title and key (Tauri's accelerator syntax).
    Item(&'static str, &'static str, Option<&'static str>),
    Separator,
}

pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub entries: &'static [Entry],
}

/// The sidebar's and Actividad's items say what they will do; the front
/// tells which (`sync_view_menu`). These are the titles at start: the
/// sidebar shown, Actividad closed.
pub const MENU: &[Section] = &[
    Section {
        id: "app",
        title: "Cúmulo",
        entries: &[
            Entry::Native(Native::About, "Acerca de Cúmulo"),
            Entry::Separator,
            Entry::Item("settings", "Ajustes…", Some("CmdOrCtrl+,")),
            Entry::Separator,
            Entry::Native(Native::Services, "Servicios"),
            Entry::Separator,
            Entry::Native(Native::Hide, "Ocultar Cúmulo"),
            Entry::Native(Native::HideOthers, "Ocultar otros"),
            Entry::Native(Native::ShowAll, "Mostrar todo"),
            Entry::Separator,
            Entry::Native(Native::Quit, "Salir de Cúmulo"),
        ],
    },
    Section {
        id: "edit",
        title: "Edición",
        entries: &[
            Entry::Native(Native::Undo, "Deshacer"),
            Entry::Native(Native::Redo, "Rehacer"),
            Entry::Separator,
            Entry::Native(Native::Cut, "Cortar"),
            Entry::Native(Native::Copy, "Copiar"),
            Entry::Native(Native::Paste, "Pegar"),
            Entry::Native(Native::SelectAll, "Seleccionar todo"),
        ],
    },
    Section {
        id: "view",
        title: "Visualización",
        entries: &[
            Entry::Item("toggle-sidebar", "Ocultar barra lateral", Some("Ctrl+Cmd+S")),
            Entry::Item("toggle-activity", "Mostrar Actividad", Some("Alt+Cmd+L")),
            Entry::Separator,
            // The keypad's «+» is the only way to show «⌘+» with Tauri's
            // accelerators («=» would show «⌘=»). The keys themselves are
            // Tauri's zoom script's, in the page (see the module's notes).
            Entry::Item("zoom-in", "Ampliar", Some("CmdOrCtrl+NumpadAdd")),
            Entry::Item("zoom-out", "Reducir", Some("CmdOrCtrl+-")),
            Entry::Item("zoom-reset", "Tamaño real", Some("CmdOrCtrl+0")),
            Entry::Separator,
            Entry::Native(Native::Fullscreen, "Entrar en pantalla completa"),
        ],
    },
    // Tauri's ids for these two: when it sets the menu it makes them the
    // app's Window menu (the system adds the window list and its tiling)
    // and Help menu (the system adds its search box).
    Section {
        id: WINDOW_SUBMENU_ID,
        title: "Ventana",
        entries: &[
            // ⌘W as with Tauri's default menu (its «File › Close Window»):
            // the only window closes and the app quits, through `RunEvent::Exit`.
            Entry::Native(Native::CloseWindow, "Cerrar"),
            Entry::Native(Native::Minimize, "Minimizar"),
            Entry::Native(Native::Zoom, "Zoom"),
            Entry::Separator,
            Entry::Native(Native::BringAllToFront, "Traer todo al frente"),
        ],
    },
    Section {
        id: HELP_SUBMENU_ID,
        title: "Ayuda",
        entries: &[Entry::Item(HELP_ID, "Cúmulo en GitHub", None)],
    },
];

pub fn sidebar_label(shown: bool) -> &'static str {
    if shown {
        "Ocultar barra lateral"
    } else {
        "Mostrar barra lateral"
    }
}

pub fn activity_label(shown: bool) -> &'static str {
    if shown {
        "Ocultar Actividad"
    } else {
        "Mostrar Actividad"
    }
}

#[cfg(target_os = "macos")]
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};

    let menu = Menu::new(app)?;
    for section in MENU {
        let submenu = Submenu::with_id(app, section.id, section.title, true)?;
        for entry in section.entries {
            match *entry {
                Entry::Separator => submenu.append(&PredefinedMenuItem::separator(app)?)?,
                Entry::Item(id, title, accelerator) => {
                    submenu.append(&MenuItem::with_id(app, id, title, true, accelerator)?)?
                }
                Entry::Native(kind, title) => submenu.append(&native(app, kind, title)?)?,
            }
        }
        menu.append(&submenu)?;
    }
    Ok(menu)
}

#[cfg(target_os = "macos")]
fn native<R: Runtime>(
    app: &AppHandle<R>,
    kind: Native,
    title: &str,
) -> tauri::Result<tauri::menu::PredefinedMenuItem<R>> {
    use tauri::menu::{AboutMetadata, PredefinedMenuItem as P};

    let text = Some(title);
    match kind {
        Native::About => {
            let info = app.package_info();
            let metadata = AboutMetadata {
                name: Some(info.name.clone()),
                version: Some(info.version.to_string()),
                ..Default::default()
            };
            P::about(app, text, Some(metadata))
        }
        Native::Services => P::services(app, text),
        Native::Hide => P::hide(app, text),
        Native::HideOthers => P::hide_others(app, text),
        Native::ShowAll => P::show_all(app, text),
        Native::Quit => P::quit(app, text),
        Native::Undo => P::undo(app, text),
        Native::Redo => P::redo(app, text),
        Native::Cut => P::cut(app, text),
        Native::Copy => P::copy(app, text),
        Native::Paste => P::paste(app, text),
        Native::SelectAll => P::select_all(app, text),
        Native::Fullscreen => P::fullscreen(app, text),
        Native::CloseWindow => P::close_window(app, text),
        Native::Minimize => P::minimize(app, text),
        Native::Zoom => P::maximize(app, text),
        Native::BringAllToFront => P::bring_all_to_front(app, text),
    }
}

/// A click on one of the app's items (or its key, when the page left it).
pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: tauri::menu::MenuEvent) {
    let id = event.id().as_ref();
    if FRONT_COMMANDS.contains(&id) {
        let _ = app.emit(MENU_EVENT, id);
    } else if id == HELP_ID {
        open_in_browser(HELP_URL);
    }
}

fn open_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(target_os = "macos"))]
    let _ = url;
}

/// The front says whether the sidebar and Actividad are shown, so their
/// items say «Ocultar…» or «Mostrar…». Nothing to do without a menu bar.
#[tauri::command]
pub fn sync_view_menu(app: AppHandle, sidebar: bool, activity: bool) {
    #[cfg(target_os = "macos")]
    {
        set_item_text(&app, "toggle-sidebar", sidebar_label(sidebar));
        set_item_text(&app, "toggle-activity", activity_label(activity));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, sidebar, activity);
}

#[cfg(target_os = "macos")]
fn set_item_text<R: Runtime>(app: &AppHandle<R>, id: &str, text: &str) {
    let Some(menu) = app.menu() else { return };
    for section in menu.items().unwrap_or_default() {
        let item = section.as_submenu().and_then(|submenu| submenu.get(id));
        if let Some(item) = item.as_ref().and_then(|item| item.as_menuitem()) {
            let _ = item.set_text(text);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muda::accelerator::Accelerator;
    use std::collections::HashMap;

    fn items() -> impl Iterator<Item = (&'static str, &'static str, Option<&'static str>)> {
        MENU.iter().flat_map(|section| {
            section.entries.iter().filter_map(|entry| match *entry {
                Entry::Item(id, title, accelerator) => Some((id, title, accelerator)),
                _ => None,
            })
        })
    }

    #[test]
    fn has_the_mac_menus_in_spanish_in_order() {
        let titles: Vec<_> = MENU.iter().map(|section| section.title).collect();
        assert_eq!(titles, ["Cúmulo", "Edición", "Visualización", "Ventana", "Ayuda"]);
        // Tauri makes these the app's Window and Help menus by their ids.
        assert_eq!(MENU[3].id, WINDOW_SUBMENU_ID);
        assert_eq!(MENU[4].id, HELP_SUBMENU_ID);
        let natives: HashMap<_, _> = MENU
            .iter()
            .flat_map(|section| section.entries.iter())
            .filter_map(|entry| match *entry {
                Entry::Native(kind, title) => Some((kind, title)),
                _ => None,
            })
            .collect();
        assert_eq!(natives[&Native::About], "Acerca de Cúmulo");
        assert_eq!(natives[&Native::Quit], "Salir de Cúmulo");
        assert_eq!(natives[&Native::Hide], "Ocultar Cúmulo");
        assert_eq!(natives[&Native::Fullscreen], "Entrar en pantalla completa");
        for kind in [Native::Undo, Native::Redo, Native::Cut, Native::Copy, Native::Paste, Native::SelectAll] {
            assert!(natives.contains_key(&kind), "Edición needs {kind:?} for the text fields");
        }
        for title in natives.values().copied().chain(items().map(|(_, title, _)| title)) {
            assert!(!title.is_empty() && !title.contains('&'), "{title:?}");
        }
    }

    #[test]
    fn every_front_command_is_an_item_once_and_the_front_knows_it() {
        let ids: Vec<_> = items().map(|(id, _, _)| id).collect();
        for command in FRONT_COMMANDS {
            assert_eq!(ids.iter().filter(|id| **id == command).count(), 1, "{command}");
        }
        let others: Vec<_> = ids.iter().filter(|id| !FRONT_COMMANDS.contains(id)).collect();
        assert_eq!(others, [&HELP_ID]);

        // main.ts handles the same ids (its MENU_COMMANDS).
        let front = include_str!("../../src/main.ts");
        let line = front
            .lines()
            .find(|line| line.starts_with("const MENU_COMMANDS"))
            .expect("MENU_COMMANDS in src/main.ts");
        for command in FRONT_COMMANDS {
            assert!(line.contains(&format!("\"{command}\"")), "main.ts lacks {command}: {line}");
        }
        assert_eq!(line.matches('"').count(), FRONT_COMMANDS.len() * 2, "{line}");
    }

    #[test]
    fn the_app_keys_parse_and_take_no_system_key() {
        // Tauri drops an accelerator it can't parse without a word.
        let mut seen: HashMap<Accelerator, &str> = HashMap::new();
        let natives = MENU
            .iter()
            .flat_map(|section| section.entries.iter())
            .filter_map(|entry| match *entry {
                Entry::Native(kind, title) => kind.accelerator().map(|key| (title, key)),
                _ => None,
            });
        let own = items().filter_map(|(_, title, key)| key.map(|key| (title, key)));
        for (title, key) in natives.chain(own) {
            let parsed: Accelerator = key.parse().unwrap_or_else(|e| panic!("{title}: {key}: {e}"));
            if let Some(other) = seen.insert(parsed, title) {
                panic!("«{title}» and «{other}» share {key}");
            }
        }
        let activity: Accelerator = "Alt+Cmd+L".parse().unwrap();
        assert!(activity.matches(
            muda::accelerator::Modifiers::ALT | muda::accelerator::Modifiers::META,
            muda::accelerator::Code::KeyL
        ));
    }

    #[test]
    fn the_toggles_say_what_they_will_do() {
        assert_eq!(sidebar_label(true), "Ocultar barra lateral");
        assert_eq!(sidebar_label(false), "Mostrar barra lateral");
        assert_eq!(activity_label(true), "Ocultar Actividad");
        assert_eq!(activity_label(false), "Mostrar Actividad");
        let start: HashMap<_, _> = items().map(|(id, title, _)| (id, title)).collect();
        assert_eq!(start["toggle-sidebar"], sidebar_label(true));
        assert_eq!(start["toggle-activity"], activity_label(false));
    }
}
