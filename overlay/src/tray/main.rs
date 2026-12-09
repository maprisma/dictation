//! maprisma-dictation-tray: the SNI tray icon for KDE Plasma and Maprisma Shell on Hyprland
//! (COSMIC has the applet). Left click toggles the overlay (`maprisma-dictation --toggle`),
//! right click shows the menu: open/close dictation, Voice settings…, Quit tray. The icon follows
//! the overlay and the voice service (src/bar.rs).
use maprisma_dictation::bar::{self, Command, Shown};
use maprisma_kit_tray::{Event, Look, MenuItem, Tray, watch::FileStamp};
use maprisma_voice::i18n::tr;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// Left click or the first menu entry: the overlay opens (and listens), or closes.
    Toggle,
    Settings,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
struct Item {
    id: i32,
    label: String,
    separator: bool,
    children: Vec<Item>,
    action: Option<Action>,
}

impl Item {
    fn find(&self, id: i32) -> Option<&Self> {
        if self.id == id { Some(self) } else { self.children.iter().find_map(|c| c.find(id)) }
    }
}

fn menu(shown: &Shown) -> Item {
    let item = |id, label: String, action| Item { id, label, separator: false, children: vec![], action };
    let mut separator = item(3, String::new(), None);
    separator.separator = true;
    let mut root = item(0, String::new(), None);
    root.children = vec![
        item(1, shown.toggle_label(), Some(Action::Toggle)),
        item(2, tr("Voice settings…"), Some(Action::Settings)),
        separator,
        item(4, tr("Quit tray"), Some(Action::Quit)),
    ];
    root
}

/// The overlay's language setting (re-read: the Manager's Voice page can change it any time).
fn set_language() {
    maprisma_voice::i18n::set_language(&maprisma_dictation::settings::read().language);
}

/// The app's menu (with its actions) as the shared tray shows it.
fn menu_of(item: &Item) -> MenuItem {
    let entry = if item.separator { MenuItem::separator(item.id) } else { MenuItem::item(item.id, item.label.clone()) };
    entry.children(item.children.iter().map(menu_of).collect())
}

/// Everything the tray shows for `shown`; the tooltip shows the icon. `icon_theme_path`:
/// where the icons are when they aren't in the icon theme's search path (a prefix install),
/// worked out once at start.
fn look(shown: &Shown, icon_theme_path: String) -> Look {
    Look {
        id: bar::SNI_ID.into(),
        // Starts with "Maprisma" in every language: the KDE "Maprisma Icons" widget picks it up.
        title: tr("Maprisma Dictation"),
        icon_name: shown.icon().into(),
        attention_icon_name: bar::ICON_LISTENING.into(),
        tooltip_title: tr("Maprisma Dictation"),
        tooltip_body: shown.status(),
        icon_theme_path,
        menu: menu_of(&menu(shown)),
        ..Default::default()
    }
}

/// Shows `shown` (or the same again in a new language): icon, title, tooltip, menu.
async fn refresh(tray: &Tray, shown: &Shown) -> zbus::Result<()> {
    let (title, menu) = (tr("Maprisma Dictation"), menu_of(&menu(shown)));
    tray.update(|l| {
        l.title = title.clone();
        l.icon_name = shown.icon().into();
        l.tooltip_title = title;
        l.tooltip_body = shown.status();
        l.menu = menu;
    })
    .await
}

/// What a tray event does: left click toggles the overlay, a menu entry its action in [menu]
/// (the app's menu as shown). Middle click: nothing of its own (the left click already does
/// the one thing).
fn action_of(event: Event, menu: &Item) -> Option<Action> {
    match event {
        Event::Activate { .. } => Some(Action::Toggle),
        Event::Menu(id) => menu.find(id).and_then(|item| item.action),
        _ => None,
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    set_language();
    let mut shown = Shown::default();
    // One tray per session: a second one ends here.
    let Some((tray, mut events)) = maprisma_kit_tray::start(bar::TRAY_NAME, look(&shown, bar::icon_theme_path(std::env::current_exe().ok().as_deref()))).await? else {
        return Ok(());
    };
    // The overlay's and the voice service's state, from the bus.
    let (shown_tx, mut shown_rx) = mpsc::unbounded_channel();
    let watch_connection = tray.connection().clone();
    tokio::spawn(async move {
        loop {
            let _ = bar::watch(&watch_connection, |shown| {
                let _ = shown_tx.send(shown);
            })
            .await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
    // Only a changed settings file is read again (a stat every 5 s, no parse).
    let mut settings = FileStamp::new(maprisma_dictation::paths::settings_file());
    let mut language = tokio::time::interval(Duration::from_secs(5));
    language.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            Some(new) = shown_rx.recv() => {
                shown = new;
                refresh(&tray, &shown).await?;
            }
            _ = language.tick() => {
                if !settings.changed() {
                    continue;
                }
                set_language();
                refresh(&tray, &shown).await?;
            }
            Some(event) = events.recv() => {
                match action_of(event, &menu(&shown)) {
                    Some(Action::Toggle) => {
                        if let Err(e) = Command::toggle().spawn() {
                            eprintln!("maprisma-dictation-tray: could not start maprisma-dictation: {e}");
                        }
                    }
                    Some(Action::Settings) => {
                        if let Err(e) = bar::settings_command().spawn() {
                            eprintln!("maprisma-dictation-tray: could not start maprisma-settings: {e}");
                        }
                    }
                    Some(Action::Quit) => return Ok(()),
                    None => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_entries() {
        maprisma_dictation::paths::test_roots();
        maprisma_voice::i18n::set_language("en");
        let m = menu(&Shown::default());
        let labels: Vec<&str> = m.children.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["Open dictation", "Voice settings…", "", "Quit tray"]);
        assert_eq!(m.find(1).unwrap().action, Some(Action::Toggle));
        assert_eq!(m.find(2).unwrap().action, Some(Action::Settings));
        assert!(m.find(3).unwrap().separator);
        assert_eq!(m.find(4).unwrap().action, Some(Action::Quit));
        assert!(m.find(99).is_none());
        assert_eq!(menu(&Shown { open: true, ..Default::default() }).find(1).unwrap().label, "Close dictation");
    }

    #[test]
    fn the_shared_menu_mirrors_the_apps() {
        maprisma_dictation::paths::test_roots();
        let ours = menu(&Shown::default());
        let shown = menu_of(&ours);
        assert_eq!(shown.children.len(), 4);
        for (a, b) in shown.children.iter().zip(&ours.children) {
            assert_eq!((a.id, a.label.as_str()), (b.id, b.label.as_str()));
            assert!(a.enabled);
            assert_eq!(a.kind == maprisma_kit_tray::Kind::Separator, b.separator);
        }
        // Quit is id 4, enabled, a plain entry.
        let quit = shown.find(4).unwrap();
        assert_eq!((quit.label.as_str(), quit.enabled, &quit.kind), (ours.find(4).unwrap().label.as_str(), true, &maprisma_kit_tray::Kind::Normal));
    }

    #[test]
    fn events_map_to_the_old_actions() {
        maprisma_dictation::paths::test_roots();
        let menu = menu(&Shown::default());
        assert_eq!(action_of(Event::Activate { x: 1, y: 2 }, &menu), Some(Action::Toggle));
        // Middle click does nothing of its own.
        assert_eq!(action_of(Event::SecondaryActivate { x: 1, y: 2 }, &menu), None);
        assert_eq!(action_of(Event::Menu(1), &menu), Some(Action::Toggle));
        assert_eq!(action_of(Event::Menu(2), &menu), Some(Action::Settings));
        assert_eq!(action_of(Event::Menu(3), &menu), None);
        assert_eq!(action_of(Event::Menu(4), &menu), Some(Action::Quit));
        assert_eq!(action_of(Event::Menu(99), &menu), None);
        assert_eq!(action_of(Event::Scroll { delta: 1, orientation: "vertical".into() }, &menu), None);
        assert_eq!(action_of(Event::MenuOpened(0), &menu), None);
        assert_eq!(action_of(Event::MenuClosed(0), &menu), None);
    }

    #[test]
    fn the_look_follows_the_overlay() {
        maprisma_dictation::paths::test_roots();
        let s = Shown::default();
        let l = look(&s, "/prefix/share/icons".into());
        assert_eq!(l.id, bar::SNI_ID);
        assert_eq!((l.icon_name.as_str(), l.attention_icon_name.as_str(), l.tooltip_icon.as_str()), (s.icon(), bar::ICON_LISTENING, ""));
        assert_eq!(l.tooltip_body, s.status());
        assert_eq!(l.icon_theme_path, "/prefix/share/icons");
        assert_eq!((l.category.as_str(), l.status), ("", maprisma_kit_tray::Status::Active));
        let open = Shown { open: true, ..Default::default() };
        assert_eq!(look(&open, String::new()).menu.find(1).unwrap().label, menu(&open).find(1).unwrap().label);
    }
}
