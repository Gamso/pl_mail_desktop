//! The tray icon's menu, and the pause it can put on notifications.

use std::time::Duration;

use chrono::{DateTime, Local, TimeDelta};
use tauri::{
    AppHandle, Manager,
    menu::{Menu, MenuItem, PredefinedMenuItem},
};

use crate::i18n::{Lang, fill, tr};
use crate::{Shared, configured, lang, open_mail_at, show_main, show_view, sync_now};

const PAUSE: TimeDelta = TimeDelta::hours(1);

/// Keeps new mail quiet for a while. Not remembered when the application is restarted.
#[derive(Default)]
pub struct Pause(Option<DateTime<Local>>);

impl Pause {
    /// When the pause ends, while there is one.
    pub fn until(&self, now: DateTime<Local>) -> Option<DateTime<Local>> {
        // A clock set back must not make the pause last longer than it was meant to.
        self.0.filter(|end| *end > now && *end - now <= PAUSE)
    }

    /// Starts a pause, or ends the one under way.
    fn toggle(&mut self, now: DateTime<Local>) {
        self.0 = match self.until(now) {
            Some(_) => None,
            None => Some(now + PAUSE),
        };
    }
}

/// Is new mail to be kept quiet right now?
pub fn paused(app: &AppHandle) -> bool {
    until(app).is_some()
}

fn until(app: &AppHandle) -> Option<DateTime<Local>> {
    app.state::<Shared>()
        .pause
        .lock()
        .unwrap()
        .until(Local::now())
}

pub fn menu(app: &AppHandle, ui: Lang) -> tauri::Result<Menu<tauri::Wry>> {
    // Before the application is set up there is no mail to write or to check.
    let ready = configured(app);
    let item = |id: &str, text: &str, enabled: bool| {
        MenuItem::with_id(app, id, text, enabled, None::<&str>)
    };
    let pause = match until(app) {
        Some(end) => fill(
            tr(ui, "tray.resume"),
            &[("time", &end.format("%H:%M").to_string())],
        ),
        None => tr(ui, "tray.pause").to_string(),
    };
    Menu::with_items(
        app,
        &[
            &item("tray:open", tr(ui, "tray.open"), true)?,
            &item("tray:new", tr(ui, "tray.new"), ready)?,
            &item("tray:check", tr(ui, "tray.check"), ready)?,
            &PredefinedMenuItem::separator(app)?,
            &item("tray:pause", &pause, ready)?,
            &PredefinedMenuItem::separator(app)?,
            &item("tray:settings", tr(ui, "tray.settings"), true)?,
            &item("tray:quit", tr(ui, "tray.quit"), true)?,
        ],
    )
}

/// The menu is built ahead, so whatever changes its text has to swap it.
pub fn refresh(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("main"), menu(app, lang(app))) {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn handle(app: &AppHandle, id: &str) {
    match id {
        "tray:open" => show_main(app),
        "tray:new" => open_mail_at(app, Some("/compose/new".to_string())),
        "tray:check" => sync_now(app),
        "tray:pause" => toggle_pause(app),
        "tray:settings" => show_view(app, "settings", ""),
        "tray:quit" => app.exit(0),
        _ => {}
    }
}

fn toggle_pause(app: &AppHandle) {
    app.state::<Shared>()
        .pause
        .lock()
        .unwrap()
        .toggle(Local::now());
    refresh(app);
    if !paused(app) {
        return;
    }
    // The menu goes back to "pause" by itself at the end. Refreshing it once too often, after a
    // pause that was ended by hand, does no harm.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let wait = PAUSE.to_std().unwrap_or_default() + Duration::from_secs(1);
        tokio::time::sleep(wait).await;
        refresh(&app);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_ends_by_itself_or_by_hand() {
        let now = Local::now();
        let later = |minutes| now + TimeDelta::minutes(minutes);
        let mut pause = Pause::default();
        assert_eq!(pause.until(now), None);
        pause.toggle(now);
        assert_eq!(pause.until(later(59)), Some(later(60)));
        assert_eq!(pause.until(later(60)), None);
        // Over: the next click starts a new one.
        pause.toggle(later(90));
        assert_eq!(pause.until(later(91)), Some(later(150)));
        pause.toggle(later(92));
        assert_eq!(pause.until(later(93)), None);
    }

    #[test]
    fn a_clock_set_back_does_not_make_it_longer() {
        let now = Local::now();
        let mut pause = Pause::default();
        pause.toggle(now);
        assert_eq!(pause.until(now - TimeDelta::hours(3)), None);
    }
}
