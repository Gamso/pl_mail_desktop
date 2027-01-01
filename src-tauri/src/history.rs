//! What the application did lately: mail it announced, checks that failed, updates. Shown by the
//! settings window's *Activity* page.
//!
//! Kept on this computer only, in one JSON file, for a month at most.

use std::{path::PathBuf, sync::Mutex, time::Duration};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::jmap::NewMail;
use crate::{hide_main, load_settings, open_mail_at, store};

const MAX_EVENTS: usize = 300;
const MAX_AGE: i64 = 30 * 24 * 3600;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// New mail that was announced.
    Mail,
    /// A check that failed, or several in a row for the same reason.
    Error,
    /// The first check that worked after some that failed.
    Restored,
    /// The application runs in a new version.
    Update,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Event {
    kind: Kind,
    /// When it happened, and when it last did for an error that lasted, in Unix seconds.
    at: i64,
    last: i64,
    count: u32,
    /// The subject, the error or the version.
    text: String,
    #[serde(default)]
    from: String,
    #[serde(default)]
    account: String,
    /// The message's id, when it can be opened.
    #[serde(default)]
    mail: Option<String>,
}

impl Event {
    fn new(kind: Kind, at: i64, text: &str) -> Self {
        Self {
            kind,
            at,
            last: at,
            count: 1,
            text: text.to_string(),
            from: String::new(),
            account: String::new(),
            mail: None,
        }
    }
}

/// The events, oldest first.
#[derive(Serialize, Deserialize, Default)]
pub struct History {
    /// The server they are about: the messages of another one cannot be opened.
    server: String,
    /// The version that ran last, to notice an update.
    version: String,
    events: Vec<Event>,
}

impl History {
    fn push(&mut self, event: Event) {
        let now = event.at;
        self.events.push(event);
        let extra = self.events.len().saturating_sub(MAX_EVENTS);
        self.events.drain(..extra);
        self.events.retain(|e| now - e.last <= MAX_AGE);
    }

    fn mails(&mut self, now: i64, mails: &[NewMail]) {
        for m in mails {
            let known = !m.id.is_empty() && m.id.chars().all(|c| c.is_ascii_digit());
            self.push(Event {
                from: m.from.clone(),
                account: m.account_name.clone(),
                mail: known.then(|| m.id.clone()),
                ..Event::new(Kind::Mail, now, &m.subject)
            });
        }
    }

    /// The outcome of a check. Gives back whether there is something new to show.
    fn checked(&mut self, now: i64, error: Option<&str>) -> bool {
        let last = self
            .events
            .iter_mut()
            .rev()
            .find(|e| matches!(e.kind, Kind::Error | Kind::Restored));
        let failing = last.filter(|e| e.kind == Kind::Error);
        match (error, failing) {
            // A server that is down for an hour is one event, not sixty.
            (Some(error), Some(e)) if e.text == error => {
                e.last = now;
                e.count += 1;
            }
            (Some(error), _) => self.push(Event::new(Kind::Error, now, error)),
            (None, Some(_)) => self.push(Event::new(Kind::Restored, now, "")),
            (None, None) => return false,
        }
        true
    }

    fn started(&mut self, now: i64, version: &str) -> bool {
        if self.version == version {
            return false;
        }
        // No version yet: this is the first launch that keeps a history, not an update.
        if !self.version.is_empty() {
            self.push(Event::new(Kind::Update, now, version));
        }
        self.version = version.to_string();
        true
    }
}

/// The history in memory, read from disk the first time it is needed.
#[derive(Default)]
pub struct Store(Mutex<Option<History>>);

fn path(app: &AppHandle) -> PathBuf {
    // Subjects and senders stay on this computer: not the folder that follows a roaming profile.
    app.path()
        .app_local_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("history.json")
}

/// Runs `change` on the history and saves it when that returns true.
fn change(app: &AppHandle, change: impl FnOnce(&mut History, i64) -> bool) {
    let server = load_settings(app).server_url;
    let store = app.state::<Store>();
    let mut slot = store.0.lock().unwrap();
    let history = slot.get_or_insert_with(|| store::read_json(&path(app)).unwrap_or_default());
    let mut changed = false;
    if history.server != server {
        history.server = server;
        history.events.clear();
        changed = true;
    }
    changed |= change(history, chrono::Local::now().timestamp());
    if !changed {
        return;
    }
    let saved = serde_json::to_string(&history)
        .map_err(std::io::Error::other)
        .and_then(|text| store::write_whole(&path(app), &text));
    if let Err(e) = saved {
        log::warn!("could not save the history: {e}");
    }
    let _ = app.emit_to("main", "history", ());
}

/// Notes that the application was launched, in case it is a new version.
pub fn started(app: &AppHandle) {
    let version = app.package_info().version.to_string();
    change(app, |history, now| history.started(now, &version));
}

/// Notes what a check found and how it ended.
pub fn checked(app: &AppHandle, found: &[NewMail], result: &Result<(), String>) {
    change(app, |history, now| {
        let news = history.checked(now, result.as_ref().err().map(String::as_str));
        history.mails(now, found);
        news || !found.is_empty()
    });
}

/// The events, newest first.
#[tauri::command]
pub fn get_history(app: AppHandle) -> Vec<Event> {
    let mut events = vec![];
    change(&app, |history, _| {
        events = history.events.iter().rev().cloned().collect();
        false
    });
    events
}

#[tauri::command]
pub fn clear_history(app: AppHandle) {
    change(&app, |history, _| {
        history.events.clear();
        true
    });
}

/// Opens one of the messages in the mail window, in place of the page that lists them.
#[tauri::command]
pub async fn open_history_mail(app: AppHandle, id: String) {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return;
    }
    hide_main(&app);
    // A dialog still on screen would keep the mail window behind it.
    for _ in 0..50 {
        if app.get_webview_window("main").is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    open_mail_at(&app, Some(format!("/mail/message/{id}")));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(history: &History) -> Vec<Kind> {
        history.events.iter().map(|e| e.kind).collect()
    }

    fn mail(id: &str) -> NewMail {
        NewMail {
            id: id.into(),
            account_id: "7".into(),
            account_name: "me@example.com".into(),
            from: "Alice".into(),
            subject: "Hello".into(),
        }
    }

    #[test]
    fn an_outage_is_one_event_until_it_ends() {
        let mut history = History::default();
        assert!(!history.checked(0, None), "nothing to say when all is well");
        for minute in 1..=60 {
            assert!(history.checked(minute * 60, Some("refused")));
        }
        assert_eq!(kinds(&history), [Kind::Error]);
        let outage = &history.events[0];
        assert_eq!((outage.at, outage.last, outage.count), (60, 3600, 60));
        // Another reason is another event, and mail in between does not split an outage.
        history.checked(3660, Some("expired"));
        history.mails(3660, &[mail("1")]);
        history.checked(3720, Some("expired"));
        assert_eq!(kinds(&history), [Kind::Error, Kind::Error, Kind::Mail]);
        assert!(history.checked(3780, None));
        assert!(!history.checked(3840, None), "said once");
        history.checked(3900, Some("expired"));
        assert_eq!(
            kinds(&history)[3..],
            [Kind::Restored, Kind::Error],
            "a new outage"
        );
    }

    #[test]
    fn only_a_message_that_can_be_opened_has_a_link() {
        let mut history = History::default();
        history.mails(0, &[mail("42"), mail("../admin"), mail("")]);
        let links: Vec<_> = history.events.iter().map(|e| e.mail.as_deref()).collect();
        assert_eq!(links, [Some("42"), None, None]);
    }

    #[test]
    fn an_update_is_noticed_at_the_next_launch() {
        let mut history = History::default();
        assert!(history.started(0, "1.0.0"));
        assert!(!history.started(1, "1.0.0"));
        assert!(history.events.is_empty(), "the first launch is no update");
        assert!(history.started(2, "1.1.0"));
        assert_eq!(kinds(&history), [Kind::Update]);
        assert_eq!(history.events[0].text, "1.1.0");
    }

    #[test]
    fn old_events_go_away() {
        let mut history = History::default();
        for i in 0..400 {
            history.mails(i, &[mail("1")]);
        }
        assert_eq!(history.events.len(), MAX_EVENTS);
        assert_eq!(history.events[0].at, 100, "the oldest went first");
        history.mails(MAX_AGE + 399, &[mail("2")]);
        assert_eq!(history.events.len(), 2, "a month is the limit");
    }
}
