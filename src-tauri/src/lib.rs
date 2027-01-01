mod actions;
mod altkey;
mod badge;
#[cfg(windows)]
mod certs;
#[cfg(windows)]
mod default_app;
mod history;
mod i18n;
#[cfg(test)]
mod i18n_tests;
mod jmap;
#[cfg(test)]
mod jmap_tests;
mod links;
#[cfg(test)]
mod links_tests;
mod mailto;
#[cfg(test)]
mod mailto_tests;
#[cfg(windows)]
mod memory;
mod push;
mod scopes;
#[cfg(test)]
mod scopes_tests;
mod startup;
#[cfg(test)]
mod startup_tests;
mod store;
mod updates;
#[cfg(test)]
mod updates_tests;
mod zoom;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent,
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as _};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_window_state::{AppHandleExt as _, StateFlags};
use tokio::sync::{Mutex, Notify};

use i18n::{Lang, fill, tr};
use jmap::{AccountCursor, Client};

/// Working name of the client, shown in titles, the About page and the tray.
const APP_NAME: &str = "plMail Desktop";
const MIN_INTERVAL: u64 = 15;

/// Injected in every frame of the mail window, the mail body's included.
///
/// WebView2 reports `window.open()` to the application but not a click on a `target="_blank"`
/// link, which pl_mail puts on every link of a mail: those clicks would do nothing at all. Turning
/// the click into the equivalent `window.open()` sends it through `on_new_window`.
const OPEN_LINKS_SCRIPT: &str = r#"
addEventListener('click', function (event) {
  if (event.defaultPrevented || event.button !== 0) return;
  var link = event.target instanceof Element ? event.target.closest('a[href]') : null;
  if (!link || (link.getAttribute('target') || '').toLowerCase() !== '_blank') return;
  event.preventDefault();
  window.open(link.href, '_blank');
}, true);
"#;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Settings {
    server_url: String,
    interval_secs: u64,
    accept_invalid_certs: bool,
    start_with_windows: bool,
    /// With `start_with_windows`: stay in the tray at logon instead of opening the mail window.
    start_in_tray: bool,
    /// Offer this application to Windows as a mail app for `mailto:` links.
    handle_mailto: bool,
    /// Look for a newer release on GitHub at launch, then once a day.
    check_updates: bool,
    /// Listen to the server's push (JMAP EventSource) to notify new mail at once.
    push: bool,
    /// `auto` follows Windows; otherwise one of plMail's locale codes (`en`, `de`, `fr`, `pi`).
    language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server_url: String::new(),
            interval_secs: 60,
            accept_invalid_certs: false,
            start_with_windows: true,
            start_in_tray: false,
            handle_mailto: false,
            check_updates: true,
            push: true,
            language: "auto".to_string(),
        }
    }
}

/// What the settings window should show next: `settings`, `history`, `about` or `unreachable`.
#[derive(Serialize, Clone, Default)]
struct ViewRequest {
    view: String,
    message: String,
}

/// What the settings window shows beside the connection: `ok`, `error` or `none`.
#[derive(Serialize, Clone, Default)]
struct StatusInfo {
    kind: String,
    text: String,
}

#[derive(Default)]
struct Shared {
    status: Mutex<StatusInfo>,
    poller: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    push: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    check_now: Arc<Notify>,
    pending_view: std::sync::Mutex<Option<ViewRequest>>,
    pending_update: std::sync::Mutex<updates::Pending>,
    /// Held while the mail window is being opened, so two requests cannot both build it.
    opening: Mutex<()>,
    /// The same for the settings window.
    opening_dialog: Mutex<()>,
    /// The settings window was told to go, but may still be there for a moment.
    dialog_closing: AtomicBool,
    /// The settings, read from disk once and replaced by `save_settings`.
    settings: std::sync::Mutex<Option<Settings>>,
    /// The app password from the credential store, read once (`Some(None)`: there is none).
    password: std::sync::Mutex<Option<Option<String>>>,
}

fn settings_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_config_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("settings.json")
}

fn read_settings(app: &AppHandle) -> Settings {
    store::read_json(&settings_path(app)).unwrap_or_default()
}

/// The settings, from memory after the first read: they are asked for at every menu action,
/// toast and status line.
fn load_settings(app: &AppHandle) -> Settings {
    app.state::<Shared>()
        .settings
        .lock()
        .unwrap()
        .get_or_insert_with(|| read_settings(app))
        .clone()
}

/// The app password, from memory after the first look in the Windows credential store. An error
/// when the store cannot be read, which is not remembered: the next call looks again.
fn stored_password(app: &AppHandle) -> keyring::Result<Option<String>> {
    let shared = app.state::<Shared>();
    let mut known = shared.password.lock().unwrap();
    if let Some(password) = known.as_ref() {
        return Ok(password.clone());
    }
    let password = store::read_password()?;
    *known = Some(password.clone());
    Ok(password)
}

fn password(app: &AppHandle) -> Option<String> {
    stored_password(app)
        .inspect_err(|e| log::warn!("could not read the app password: {e}"))
        .ok()
        .flatten()
}

fn lang(app: &AppHandle) -> Lang {
    Lang::resolve(&load_settings(app).language)
}

fn configured(app: &AppHandle) -> bool {
    password(app).is_some() && !load_settings(app).server_url.is_empty()
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        // A dialog over the mail: the mail stays out of reach until it is closed.
        set_mail_enabled(app, false);
        center_on_mail(app, &w);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Centres a dialog over the mail window, or on the screen when there is no mail window showing.
fn center_on_mail(app: &AppHandle, dialog: &tauri::WebviewWindow) {
    let mail = app
        .get_webview_window("web")
        .filter(|m| m.is_visible().unwrap_or(false) && !m.is_minimized().unwrap_or(false));
    let placed = mail.and_then(|m| {
        let (pos, size) = (m.outer_position().ok()?, m.outer_size().ok()?);
        let own = dialog.outer_size().ok()?;
        let mut x = pos.x + (size.width as i32 - own.width as i32) / 2;
        let mut y = pos.y + (size.height as i32 - own.height as i32) / 2;
        // Stay on the screen the mail window is on, even when it is half off it.
        if let Ok(Some(screen)) = m.current_monitor() {
            let (origin, extent) = (screen.position(), screen.size());
            x = x.clamp(
                origin.x,
                (origin.x + extent.width as i32 - own.width as i32).max(origin.x),
            );
            y = y.clamp(
                origin.y,
                (origin.y + extent.height as i32 - own.height as i32).max(origin.y),
            );
        }
        dialog.set_position(tauri::PhysicalPosition::new(x, y)).ok()
    });
    if placed.is_none() {
        let _ = dialog.center();
    }
}

/// Closes the settings/about/error window and hands the mail window its input and the focus back.
fn hide_main(app: &AppHandle) {
    // Re-enable the mail window before hiding the dialog: Windows hands the focus to the next
    // window it can activate, and a disabled one is skipped in favour of some other application.
    set_mail_enabled(app, true);
    // Closed for good rather than hidden: its web view keeps half a dozen processes running, for
    // a window that is hardly ever opened.
    if let Some(w) = app.get_webview_window("main") {
        app.state::<Shared>().dialog_closing.store(true, Relaxed);
        let _ = w.destroy();
    }
    if let Some(mail) = app.get_webview_window("web")
        && mail.is_visible().unwrap_or(false)
        && !mail.is_minimized().unwrap_or(false)
    {
        let _ = mail.set_focus();
    }
}

fn set_mail_enabled(app: &AppHandle, enabled: bool) {
    if let Some(w) = app.get_webview_window("web") {
        let _ = w.set_enabled(enabled);
    }
}

/// Brings up the settings window on one of its pages, building it if it is not open.
fn show_view(app: &AppHandle, view: &str, message: &str) {
    *app.state::<Shared>().pending_view.lock().unwrap() = Some(ViewRequest {
        view: view.to_string(),
        message: message.to_string(),
    });
    let app = app.clone();
    // Windows deadlocks when a window is built from the event-loop thread.
    tauri::async_runtime::spawn(async move {
        let shared = app.state::<Shared>();
        let _opening = shared.opening_dialog.lock().await;
        // One that is being closed cannot show anything any more: wait for it to be gone.
        if shared.dialog_closing.swap(false, Relaxed) {
            for _ in 0..100 {
                if app.get_webview_window("main").is_none() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        if app.get_webview_window("main").is_some() {
            // The page re-reads the request itself; the event only tells it to do so.
            let _ = app.emit_to("main", "view", ());
            show_window(&app);
        } else if let Err(e) = build_dialog(&app) {
            log::error!("could not open the settings window: {e}");
        }
    });
}

/// Builds the settings window as `tauri.conf.json` describes it. It is shown once its page is
/// loaded, so that it does not open blank.
fn build_dialog(app: &AppHandle) -> tauri::Result<()> {
    let config = app.config().app.windows.iter().find(|w| w.label == "main");
    let config = config.ok_or(tauri::Error::WindowNotFound)?;
    WebviewWindowBuilder::from_config(app, config)?
        .on_page_load(|window, page| {
            if page.event() == PageLoadEvent::Finished {
                show_window(window.app_handle());
            }
        })
        .build()?;
    Ok(())
}

async fn set_status(app: &AppHandle, ok: bool, text: &str) {
    let status = StatusInfo {
        kind: if ok { "ok" } else { "error" }.to_string(),
        text: text.to_string(),
    };
    if !ok {
        log::warn!("check failed: {text}");
    }
    // The settings window shows it as it changes, instead of asking every few seconds.
    let _ = app.emit_to("main", "status", status.clone());
    *app.state::<Shared>().status.lock().await = status;
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(format!("{APP_NAME} — {text}")));
    }
}

/// A toast: a title, up to two lines of text and action buttons given as `(label, action)`.
/// `on_click` runs when the user clicks it, with `None` for the toast itself and the button's action
/// for a button. Unpackaged dev builds borrow PowerShell's identity, otherwise Windows would not
/// show the toast at all.
#[cfg(windows)]
fn toast(
    app: &AppHandle,
    title: &str,
    lines: &[&str],
    buttons: &[(&str, &str)],
    on_click: impl Fn(&AppHandle, Option<String>) + Send + 'static,
) {
    let app_id = if cfg!(debug_assertions) {
        tauri_winrt_notification::Toast::POWERSHELL_APP_ID
    } else {
        "fr.gamso.plmailclient"
    };
    let handle = app.clone();
    let mut toast = tauri_winrt_notification::Toast::new(app_id).title(title);
    if let Some(first) = lines.first() {
        toast = toast.text1(first);
    }
    if let Some(second) = lines.get(1) {
        toast = toast.text2(second);
    }
    for (label, action) in buttons {
        toast = toast.add_button(label, action);
    }
    let shown = toast
        .on_activated(move |action| {
            on_click(&handle, action);
            Ok(())
        })
        .show();
    if let Err(e) = shown {
        log::warn!("toast failed: {e}");
    }
}

#[cfg(not(windows))]
fn toast(
    _app: &AppHandle,
    _title: &str,
    _lines: &[&str],
    _buttons: &[(&str, &str)],
    _on_click: impl Fn(&AppHandle, Option<String>) + Send + 'static,
) {
}

/// A toast whose click brings up the mail window, on one of pl_mail's pages when `target` is given.
fn notify(app: &AppHandle, title: &str, body: &str, target: Option<String>) {
    toast(app, title, &[body], &[], move |app, _| {
        open_mail_at(app, target.clone())
    });
}

/// Notifies the mail one check found, all accounts together: past three messages, a single
/// toast stands for all of them.
fn notify_mails(app: &AppHandle, mails: &[jmap::NewMail]) {
    let ui = lang(app);
    if mails.len() > 3 {
        let text = fill(tr(ui, "toast.many"), &[("n", &mails.len().to_string())]);
        // Several at once: land on the inbox, where they all are.
        notify(app, "plMail", &text, Some("/mail/inbox".to_string()));
        return;
    }
    for m in mails {
        let title = fill(
            tr(ui, "toast.received_one"),
            &[("account", &m.account_name)],
        );
        let subject: String = m.subject.chars().take(200).collect();
        let sender = fill(tr(ui, "toast.from"), &[("sender", &m.from)]);

        // pl_mail's address for a message is its JMAP id; anything that is not plain digits
        // would not match its route anyway, so it gets neither a link nor buttons.
        let known = m.id.chars().all(|c| c.is_ascii_digit());
        let target = known.then(|| format!("/mail/message/{}", m.id));
        let reply = known.then(|| format!("/compose/reply/{}", m.id));
        let buttons = [
            (tr(ui, "toast.btn_reply"), "reply"),
            (tr(ui, "toast.btn_read"), "read"),
            (tr(ui, "toast.btn_delete"), "delete"),
        ];
        let (account_id, email_id) = (m.account_id.clone(), m.id.clone());
        toast(
            app,
            &title,
            &[subject.as_str(), sender.as_str()],
            if known { &buttons } else { &[] },
            move |app, action| match action.as_deref() {
                Some("reply") => open_mail_at(app, reply.clone()),
                Some("read") => {
                    actions::run(app, &account_id, &email_id, actions::MailAction::MarkRead)
                }
                Some("delete") => {
                    actions::run(app, &account_id, &email_id, actions::MailAction::Trash)
                }
                _ => open_mail_at(app, target.clone()),
            },
        );
    }
}

/// The longest wait between two checks while the server refuses the app password.
const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);

/// One check of every account. New mail found in the others is still handed back when one account
/// fails, so it gets notified.
async fn check_accounts(
    client: &Client,
    api_url: &mut String,
    cursors: &mut Vec<AccountCursor>,
    need_session: &mut bool,
    found: &mut Vec<jmap::NewMail>,
) -> Result<(), String> {
    if *need_session {
        let session = client.session().await?;
        *api_url = session.api_url;
        *cursors = jmap::merge_cursors(std::mem::take(cursors), session.mail_accounts);
        *need_session = false;
    }
    let known = client.session_state();
    let result = client.check_all(api_url, cursors, found).await;
    // The session moved: an account was connected or removed in pl_mail since it was read.
    if known.is_some() && client.session_state() != known {
        *need_session = true;
    }
    result
}

async fn run_poller(app: AppHandle) {
    let settings = load_settings(&app);
    let Some(token) = password(&app) else { return };
    let interval = Duration::from_secs(settings.interval_secs.max(MIN_INTERVAL));
    let ui = Lang::resolve(&settings.language);
    let client = match Client::new(
        &settings.server_url,
        &token,
        settings.accept_invalid_certs,
        ui,
    ) {
        Ok(c) => c,
        Err(e) => return set_status(&app, false, &e).await,
    };
    let check_now = app.state::<Shared>().check_now.clone();

    let mut api_url = String::new();
    let mut cursors: Vec<AccountCursor> = vec![];
    // The session (apiUrl, accounts) is read again after an error, but the accounts keep their
    // Email state: what arrived while the server was out of reach is still news.
    let mut need_session = true;
    let mut wait = interval;
    let mut warned_unauthorized = false;

    loop {
        let mut found = vec![];
        let result = check_accounts(
            &client,
            &mut api_url,
            &mut cursors,
            &mut need_session,
            &mut found,
        )
        .await;
        history::checked(&app, &found, &result);
        if !found.is_empty() {
            notify_mails(&app, &found);
        }

        match result {
            Ok(()) => {
                wait = interval;
                warned_unauthorized = false;
                let unread: u64 = cursors.iter().map(|c| c.unread).sum();
                let mut text = fill(
                    tr(ui, "status.ok"),
                    &[("unread", &unread.to_string()), ("time", &now_hhmm())],
                );
                if !found.is_empty() {
                    text.push_str(&fill(
                        tr(ui, "status.new"),
                        &[("n", &found.len().to_string())],
                    ));
                }
                badge::set(&app, unread);
                set_status(&app, true, &text).await;
            }
            Err(e) => {
                need_session = true;
                // The accounts that did answer still count.
                if cursors.iter().any(|c| c.state.is_some()) {
                    badge::set(&app, cursors.iter().map(|c| c.unread).sum());
                }
                if jmap::is_unauthorized(ui, &e) {
                    // Asking again every minute will not bring the password back: say it once,
                    // then ask less and less often until the settings are saved again.
                    if !warned_unauthorized {
                        warned_unauthorized = true;
                        toast(&app, &e, &[tr(ui, "toast.unauthorized")], &[], |app, _| {
                            show_view(app, "settings", "")
                        });
                    }
                    wait = (wait * 2).min(MAX_BACKOFF);
                } else {
                    wait = interval;
                }
                set_status(&app, false, &e).await;
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = check_now.notified() => {}
        }
    }
}

/// Starts listening to the server's push, when the setting allows it.
fn start_push(app: &AppHandle) -> Option<tauri::async_runtime::JoinHandle<()>> {
    let settings = load_settings(app);
    if !settings.push {
        return None;
    }
    let token = password(app)?;
    let ui = Lang::resolve(&settings.language);
    let client = Client::new(
        &settings.server_url,
        &token,
        settings.accept_invalid_certs,
        ui,
    )
    .ok()?;
    let http = push::http_client(settings.accept_invalid_certs).ok()?;
    let check_now = app.state::<Shared>().check_now.clone();
    let app = app.clone();
    // Only while the mail window is shown: pl_mail asks clients not to hold the stream in the
    // background, where each one would keep a server worker busy.
    let foreground = move || {
        app.get_webview_window("web")
            .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true))
    };
    Some(tauri::async_runtime::spawn(push::run(
        client, http, token, check_now, foreground,
    )))
}

fn now_hhmm() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

fn restart_poller(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let shared = app.state::<Shared>();
        let mut slot = shared.poller.lock().await;
        let mut push_slot = shared.push.lock().await;
        for handle in [slot.take(), push_slot.take()].into_iter().flatten() {
            handle.abort();
        }
        if configured(&app) {
            *slot = Some(tauri::async_runtime::spawn(run_poller(app.clone())));
            *push_slot = start_push(&app);
        }
    });
}

#[derive(Serialize)]
struct SettingsView {
    #[serde(flatten)]
    settings: Settings,
    has_password: bool,
    /// The language the windows should use right now, `auto` already resolved.
    ui_language: &'static str,
}

#[tauri::command]
fn get_settings(app: AppHandle) -> SettingsView {
    let settings = load_settings(&app);
    SettingsView {
        ui_language: Lang::resolve(&settings.language).code(),
        settings,
        has_password: password(&app).is_some(),
    }
}

#[tauri::command]
async fn get_status(app: AppHandle) -> StatusInfo {
    let status = app.state::<Shared>().status.lock().await.clone();
    if status.text.is_empty() {
        StatusInfo {
            kind: "none".to_string(),
            text: tr(lang(&app), "status.none").to_string(),
        }
    } else {
        status
    }
}

#[derive(Serialize)]
struct About {
    name: &'static str,
    version: String,
}

#[tauri::command]
fn get_about(app: AppHandle) -> About {
    About {
        name: APP_NAME,
        version: app.package_info().version.to_string(),
    }
}

/// Hands the page whatever `show_view` queued, or nothing when it has already been handed over.
#[tauri::command]
fn take_view(app: AppHandle) -> Option<ViewRequest> {
    app.state::<Shared>().pending_view.lock().unwrap().take()
}

/// Checks the credentials against the server first, so a typo never gets saved.
#[tauri::command]
async fn save_settings(
    app: AppHandle,
    mut settings: Settings,
    app_password: Option<String>,
) -> Result<(), String> {
    settings.server_url = settings.server_url.trim().trim_end_matches('/').to_string();
    let ui = Lang::resolve(&settings.language);
    if !settings.server_url.starts_with("http://") && !settings.server_url.starts_with("https://") {
        return Err(tr(ui, "err.scheme").to_string());
    }
    settings.interval_secs = settings.interval_secs.max(MIN_INTERVAL);

    let token = match app_password.filter(|p| !p.is_empty()) {
        Some(p) => p,
        None => {
            let saved = password(&app).ok_or_else(|| tr(ui, "err.need_password").to_string())?;
            // Another server must not receive a password that was not made for it.
            if !store::same_server(&load_settings(&app).server_url, &settings.server_url) {
                return Err(tr(ui, "err.other_server").to_string());
            }
            saved
        }
    };
    let client = Client::new(
        &settings.server_url,
        &token,
        settings.accept_invalid_certs,
        ui,
    )?;
    client.session().await?;

    store::save_password(&token)
        .map_err(|e| fill(tr(ui, "err.save_password"), &[("e", &e.to_string())]))?;
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    store::write_whole(&settings_path(&app), &text).map_err(|e| e.to_string())?;
    {
        let shared = app.state::<Shared>();
        *shared.settings.lock().unwrap() = Some(settings.clone());
        *shared.password.lock().unwrap() = Some(Some(token.clone()));
    }

    // A development build must not point Windows' autostart entry at its own exe, which would
    // replace the installed application's entry.
    if !cfg!(debug_assertions) {
        let launcher = app.autolaunch();
        let _ = if settings.start_with_windows {
            launcher.enable()
        } else {
            launcher.disable()
        };
    }

    offer_for_mailto(settings.handle_mailto);

    // The mail window may point at the old address or certificate rules.
    if let Some(w) = app.get_webview_window("web") {
        let _ = w.destroy();
    }
    refresh_tray_menu(&app);
    restart_poller(&app);
    hide_main(&app);
    open_mail(&app);
    Ok(())
}

/// Lists the application among Windows' mail apps, or takes it off the list. As for autostart, a
/// development build leaves the installed application's registration alone.
#[cfg(windows)]
fn offer_for_mailto(offer: bool) {
    if cfg!(debug_assertions) {
        return;
    }
    let done = if offer {
        std::env::current_exe().and_then(|exe| {
            default_app::register(&exe, APP_NAME, "Opens mailto: links in your pl_mail inbox")
        })
    } else {
        default_app::unregister()
    };
    if let Err(e) = done {
        log::warn!("mailto registration failed: {e}");
    }
}

#[cfg(not(windows))]
fn offer_for_mailto(_offer: bool) {}

#[tauri::command]
fn check_now(app: AppHandle) {
    app.state::<Shared>().check_now.notify_one();
}

#[tauri::command]
fn send_test_notification(app: AppHandle) {
    let ui = lang(&app);
    let title = fill(
        tr(ui, "toast.received_one"),
        &[("account", "you@example.com")],
    );
    let sender = fill(tr(ui, "toast.from"), &[("sender", APP_NAME)]);
    // The buttons are shown but do nothing: there is no real message behind this one.
    toast(
        &app,
        &title,
        &[tr(ui, "toast.test"), sender.as_str()],
        &[
            (tr(ui, "toast.btn_reply"), "reply"),
            (tr(ui, "toast.btn_read"), "read"),
            (tr(ui, "toast.btn_delete"), "delete"),
        ],
        |_, _| {},
    );
}

/// Windows will not let an application make itself the default mail app, so the user picks
/// it in its own settings page.
#[tauri::command]
fn open_default_apps(app: AppHandle) {
    let _ = app
        .opener()
        .open_url("ms-settings:defaultapps", None::<&str>);
}

#[tauri::command]
fn retry_open(app: AppHandle) {
    open_mail(&app);
}

/// Does the server answer again? Asked now and then by the "server unreachable" page, which opens
/// the mail as soon as it does. `false` once the page is out of sight: nobody is waiting any more,
/// and the mail window must not pop up on its own.
#[tauri::command]
async fn server_is_back(app: AppHandle) -> Result<bool, String> {
    let waiting = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false));
    if !waiting {
        return Ok(false);
    }
    let settings = load_settings(&app);
    let ui = Lang::resolve(&settings.language);
    jmap::probe(&settings.server_url, settings.accept_invalid_certs, ui).await?;
    Ok(true)
}

/// Carries out what `links::classify` decided for a link that asked for a window of its own.
fn follow_link(app: &AppHandle, server: &tauri::Url, target: &tauri::Url) {
    match links::classify(server, target) {
        links::LinkAction::OpenInBrowser(url) => {
            let _ = app.opener().open_url(url.as_str(), None::<&str>);
        }
        links::LinkAction::OpenHere(url) => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(w) = app.get_webview_window("web") {
                    let _ = w.navigate(url);
                }
            });
        }
        links::LinkAction::Compose(path) => open_mail_at(app, Some(path)),
        links::LinkAction::Ignore => {}
    }
}

/// Names the site in the title bar while a sign-in shows a page that is not the server's: the
/// window has no address bar, and a password is about to be typed in it.
fn show_site(app: &AppHandle, server: &tauri::Url, target: &tauri::Url) {
    let title = match target.host_str() {
        Some(host) if target.origin() != server.origin() => format!("{host} — {APP_NAME}"),
        _ => APP_NAME.to_string(),
    };
    let app = app.clone();
    // This runs inside WebView2's own callback: hand the work to another thread.
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window("web") {
            let _ = w.set_title(&title);
        }
    });
}

/// What launching the app again should show: the mail, or the setup if there is none yet.
fn show_main(app: &AppHandle) {
    if configured(app) {
        open_mail(app);
    } else {
        show_view(app, "settings", "");
    }
}

/// Shows the pl_mail web UI in its own window, or the unreachable page when the
/// server does not answer. The mail window loads a remote page, so it is
/// deliberately absent from every capability: it cannot call our commands.
fn open_mail(app: &AppHandle) {
    open_mail_at(app, None);
}

/// Opens the mail window at logon. The network is often not up yet then, so keep trying for a
/// minute before calling the server unreachable.
fn open_mail_after_logon(app: &AppHandle) {
    const ATTEMPTS: u32 = 12;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for attempt in 1..=ATTEMPTS {
            match open_mail_window(&app, None).await {
                Ok(()) => return,
                Err(e) if attempt == ATTEMPTS => show_view(&app, "unreachable", &e),
                Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
            }
        }
    });
}

/// Same, landing on one of pl_mail's pages (`/mail/message/42`) instead of wherever it was.
fn open_mail_at(app: &AppHandle, path: Option<String>) {
    let app = app.clone();
    // Windows deadlocks when a window is built from the event-loop thread.
    tauri::async_runtime::spawn(async move {
        if let Err(e) = open_mail_window(&app, path).await {
            log::warn!("could not open the mail window: {e}");
            show_view(&app, "unreachable", &e);
        }
    });
}

async fn open_mail_window(app: &AppHandle, path: Option<String>) -> Result<(), String> {
    // A second request (a double click on the tray icon, a toast clicked during startup) waits
    // for the first one, then finds the window built.
    let shared = app.state::<Shared>();
    let _opening = shared.opening.lock().await;
    let settings = load_settings(app);
    let ui = Lang::resolve(&settings.language);
    let url = settings
        .server_url
        .parse::<tauri::Url>()
        .map_err(|_| tr(ui, "err.no_server").to_string())?;
    // Where to land: the page asked for, on the configured server.
    let server = url.clone();
    let links_app = app.clone();
    let landing = path.as_deref().and_then(|p| {
        format!("{}{p}", settings.server_url)
            .parse::<tauri::Url>()
            .ok()
    });
    if let Some(w) = app.get_webview_window("web") {
        if app
            .get_webview_window("main")
            .and_then(|m| m.is_visible().ok())
            .unwrap_or(false)
        {
            // A dialog is open over the mail: it stays on top, but the page asked for (a toast's
            // message) is still opened behind it.
            if let Some(target) = landing {
                let _ = w.navigate(target);
            }
            show_window(app);
            return Ok(());
        }
        #[cfg(windows)]
        memory::keep_low(&w, false);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        badge::apply(app);
        if let Some(target) = landing {
            let _ = w.navigate(target);
        }
        return Ok(());
    }
    jmap::probe(&settings.server_url, settings.accept_invalid_certs, ui).await?;

    let args = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";
    let menu = mail_menu(app, ui).map_err(|e| e.to_string())?;
    let first_page = landing.unwrap_or(url);
    // With a self-signed certificate, the window starts blank: the handler that accepts the
    // server's certificate has to be in place before the server is asked for anything.
    let start = if settings.accept_invalid_certs {
        "about:blank"
            .parse()
            .map_err(|_| "about:blank".to_string())?
    } else {
        first_page.clone()
    };
    let nav_app = app.clone();
    let nav_server = server.clone();
    let cert_server = server.clone();
    let sign_in = std::sync::Mutex::new(links::SignIn::default());

    let window = WebviewWindowBuilder::new(app, "web", WebviewUrl::External(start))
        .title(APP_NAME)
        .inner_size(1280.0, 820.0)
        .menu(menu)
        .initialization_script_for_all_frames(OPEN_LINKS_SCRIPT)
        // Links in a mail ask for a window of their own; a bare window would ignore them.
        .on_new_window(move |target, _| {
            follow_link(&links_app, &server, &target);
            NewWindowResponse::Deny
        })
        // The window itself only ever shows the server (and a sign-in it started): anything
        // else goes to the browser, so a mail cannot pass a foreign page off as the mail client.
        .on_navigation(move |target| {
            let now = std::time::Instant::now();
            let mut sign_in = sign_in.lock().unwrap();
            let active = sign_in.active(now);
            match links::navigation(&nav_server, target, active) {
                links::Navigation::Stay => {
                    if target.origin() == nav_server.origin() {
                        sign_in.end();
                    }
                    if active {
                        show_site(&nav_app, &nav_server, target);
                    }
                    true
                }
                links::Navigation::StartSignIn => {
                    sign_in.start(now);
                    show_site(&nav_app, &nav_server, target);
                    true
                }
                links::Navigation::Compose(path) => {
                    open_mail_at(&nav_app, Some(path));
                    false
                }
                links::Navigation::OpenInBrowser(url) => {
                    let _ = nav_app.opener().open_url(url.as_str(), None::<&str>);
                    false
                }
                links::Navigation::Refuse => false,
            }
        })
        .additional_browser_args(args)
        // WebView2 refuses two windows on one data folder with different launch
        // options; the settings window has its own, so this one gets a folder too.
        .data_directory(
            app.path()
                .app_local_data_dir()
                .unwrap_or_default()
                .join("webview-plmail"),
        )
        .build()
        .map_err(|e| fill(tr(ui, "err.window"), &[("e", &e.to_string())]))?;

    if settings.accept_invalid_certs {
        #[cfg(windows)]
        certs::accept_for(&window, cert_server);
        // Queued after the handler, on the same thread: it is attached by the time this runs.
        let _ = window.navigate(first_page);
    }

    // The menu bar stays out of sight until Alt is pressed.
    let _ = window.hide_menu();
    // Size and position come back through the window-state plugin; the zoom is ours.
    zoom::restore(app, &window);
    altkey::attach(&window);
    badge::apply(app);
    hide_main(app);
    Ok(())
}

/// The menu bar of the mail window (shown with Alt), laid out like Thunderbird's. Item ids
/// starting with `go:` carry the pl_mail page to open (mail folders sit under `/mail`, the
/// settings pages are sections of `/settings`); `act:` ones are handled by `handle_menu`.
/// Thunderbird's Message menu is left out on purpose: it acts on the selected message, which
/// lives inside the web page where this application has no hands.
fn mail_menu(app: &AppHandle, ui: Lang) -> tauri::Result<Menu<tauri::Wry>> {
    let item = |id: &str, key: &str| MenuItem::with_id(app, id, tr(ui, key), true, None::<&str>);
    let sep = || PredefinedMenuItem::separator(app);
    let about = MenuItem::with_id(
        app,
        "menu-about",
        fill(tr(ui, "menu.about"), &[("name", APP_NAME)]),
        true,
        None::<&str>,
    )?;
    let sub = |key: &str, items: &[&dyn tauri::menu::IsMenuItem<tauri::Wry>]| {
        Submenu::with_items(app, tr(ui, key), true, items)
    };

    let file = sub(
        "menu.file",
        &[
            &item("act:new-message", "file.new_message")?,
            &item("act:check", "file.check")?,
            &sep()?,
            &item("act:print", "file.print")?,
            &sep()?,
            &item("act:close", "file.close")?,
            &item("act:quit", "file.quit")?,
        ],
    )?;
    let view = sub(
        "menu.view",
        &[
            &item("act:reload", "view.reload")?,
            &item("act:back", "view.back")?,
            &item("act:forward", "view.forward")?,
            &sep()?,
            &item("act:zoom-in", "view.zoom_in")?,
            &item("act:zoom-out", "view.zoom_out")?,
            &item("act:zoom-reset", "view.zoom_reset")?,
            &sep()?,
            &item("act:fullscreen", "view.fullscreen")?,
        ],
    )?;
    let go = sub(
        "menu.go",
        &[
            &item("go:/mail/inbox", "go.inbox")?,
            &item("go:/mail/starred", "go.starred")?,
            &item("go:/mail/snoozed", "go.snoozed")?,
            &item("go:/mail/drafts", "go.drafts")?,
            &item("go:/mail/sent", "go.sent")?,
            &item("go:/mail/archive", "go.archive")?,
            &item("go:/mail/spam", "go.spam")?,
            &item("go:/mail/trash", "go.trash")?,
            &item("go:/mail/all", "go.all")?,
            &sep()?,
            &item("go:/calendar", "go.calendar")?,
            &item("go:/contacts", "go.contacts")?,
        ],
    )?;
    let tools = sub(
        "menu.tools",
        &[
            &item("go:/settings?section=filters", "tools.filters")?,
            &item("go:/settings?section=templates", "tools.templates")?,
            &item("go:/settings?section=integrations", "tools.integrations")?,
            &item("go:/settings?section=app-passwords", "tools.app_passwords")?,
            &sep()?,
            &item("menu-plmail-settings", "menu.plmail_settings")?,
            &item("menu-admin", "menu.admin")?,
            &sep()?,
            &item("menu-history", "menu.history")?,
            &item("menu-client-settings", "menu.client_settings")?,
        ],
    )?;
    let help = sub(
        "menu.help",
        &[
            &item("act:shortcuts", "help.shortcuts")?,
            &item("go:/whats-new", "help.whats_new")?,
            &sep()?,
            &item("act:check-updates", "menu.check_updates")?,
            &item("act:data-folder", "help.data_folder")?,
            &item("act:logs-folder", "help.logs_folder")?,
            &sep()?,
            &about,
        ],
    )?;
    Menu::with_items(app, &[&file, &view, &go, &tools, &help])
}

/// What a click on the mail window's menu bar does.
fn handle_menu(app: &AppHandle, id: &str) {
    let web = app.get_webview_window("web");
    // Whatever is picked, the bar goes away again, as in Thunderbird.
    if let Some(w) = &web {
        let _ = w.hide_menu();
    }
    if let Some(path) = id.strip_prefix("go:") {
        return open_web_page(app, path);
    }
    match id {
        "menu-plmail-settings" => open_web_page(app, "/settings"),
        "menu-admin" => open_web_page(app, "/admin"),
        "menu-client-settings" => show_view(app, "settings", ""),
        "menu-history" => show_view(app, "history", ""),
        "menu-about" => show_view(app, "about", ""),
        "act:check" => sync_now(app),
        "act:quit" => app.exit(0),
        "act:check-updates" => updates::check_manually(app),
        "act:data-folder" => {
            if let Ok(dir) = app.path().app_config_dir() {
                let _ = app.opener().open_path(dir.to_string_lossy(), None::<&str>);
            }
        }
        "act:logs-folder" => {
            if let Ok(dir) = app.path().app_log_dir() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = app.opener().open_path(dir.to_string_lossy(), None::<&str>);
            }
        }
        _ => {
            let Some(w) = web else { return };
            match id {
                // The sidebar's own link opens the composer in its dock; fall back to the inbox
                // when the page being shown has no sidebar.
                "act:new-message" => {
                    let _ = w.eval(
                        "(document.querySelector('a[href$=\"/compose/new\"]') || { click() { location.href = '/compose/new'; } }).click();",
                    );
                }
                // pl_mail's own, themed dialog; with shortcuts switched off it does not exist,
                // so land on the settings section where they can be switched back on.
                "act:shortcuts" => {
                    let _ = w.eval(
                        "(document.querySelector(\"[data-shortcut='help']\") || { click() { location.href = '/settings?section=shortcuts'; } }).click();",
                    );
                }
                "act:print" => {
                    let _ = w.print();
                }
                "act:close" => hide_mail(&w),
                "act:reload" => {
                    let _ = w.reload();
                }
                "act:back" => {
                    let _ = w.eval("history.back();");
                }
                "act:forward" => {
                    let _ = w.eval("history.forward();");
                }
                "act:zoom-in" => zoom::set(app, &w, zoom::current() + zoom::STEP),
                "act:zoom-out" => zoom::set(app, &w, zoom::current() - zoom::STEP),
                "act:zoom-reset" => zoom::set(app, &w, zoom::DEFAULT),
                "act:fullscreen" => {
                    let _ = w.set_fullscreen(!w.is_fullscreen().unwrap_or(false));
                }
                _ => {}
            }
        }
    }
}

/// "Sync now": presses pl_mail's own sync button, which makes the server fetch from Gmail,
/// IMAP and the others, then re-reads the server a little later so the badge and the
/// notifications catch up. Without the mail window open there is no button to press, so
/// only the re-read happens.
fn sync_now(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("web") {
        let _ = w.eval("document.querySelector('[data-sync-now-bar]')?.click();");
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let check = app.state::<Shared>().check_now.clone();
        check.notify_one();
        tokio::time::sleep(Duration::from_secs(8)).await;
        check.notify_one();
    });
}

/// What the window-state plugin remembers of the mail window. The settings dialog is left out:
/// it is always centred over the mail.
fn window_state_flags() -> StateFlags {
    StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED
}

/// Writes the mail window's size and position to disk now. The plugin does it at exit, but the
/// window mostly goes to the tray, and a Windows shutdown does not always let the exit run.
fn save_window_state(app: &AppHandle) {
    if let Err(e) = app.save_window_state(window_state_flags()) {
        log::warn!("could not save the window state: {e}");
    }
}

/// Puts the mail window away in the tray.
fn hide_mail(mail: &tauri::WebviewWindow) {
    save_window_state(mail.app_handle());
    let _ = mail.hide();
    #[cfg(windows)]
    memory::keep_low(mail, true);
}

fn tray_menu(app: &AppHandle, ui: Lang) -> tauri::Result<Menu<tauri::Wry>> {
    let item = |id: &str, key: &str| MenuItem::with_id(app, id, tr(ui, key), true, None::<&str>);
    Menu::with_items(
        app,
        &[
            &item("open", "tray.open")?,
            &item("prefs", "tray.settings")?,
            &item("quit", "tray.quit")?,
        ],
    )
}

/// The tray menu is built once, so a language change has to swap it.
fn refresh_tray_menu(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("main"), tray_menu(app, lang(app))) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Opens one of pl_mail's own pages (its settings, its admin panel) in the mail window.
fn open_web_page(app: &AppHandle, path: &str) {
    let (app, path) = (app.clone(), path.to_string());
    tauri::async_runtime::spawn(async move {
        let base = load_settings(&app).server_url;
        if let (Ok(url), Some(w)) = (
            format!("{base}{path}").parse::<tauri::Url>(),
            app.get_webview_window("web"),
        ) {
            let _ = w.hide_menu();
            let _ = w.navigate(url);
            let _ = w.set_focus();
        }
    });
}

#[tauri::command]
fn close_dialog(app: AppHandle) {
    hide_main(&app);
}

/// What a launch does once the application is configured.
fn start(app: &AppHandle) {
    restart_poller(app);
    let args: Vec<String> = std::env::args().collect();
    // Started by a `mailto:` link: open the composer. Otherwise show the mail, except at logon
    // when the user prefers the tray only.
    if let Some(path) = mailto::from_args(&args) {
        open_mail_at(app, Some(path));
    } else if startup::opens_window(&args, load_settings(app).start_in_tray) {
        if startup::at_logon(&args) {
            open_mail_after_logon(app);
        } else {
            open_mail(app);
        }
    }
}

/// The credential store may not be ready right at logon. Keep trying for a minute instead of
/// taking the application for one that was never set up.
fn start_when_readable(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for _ in 0..12 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if stored_password(&app).is_ok() {
                break;
            }
        }
        if configured(&app) {
            start(&app);
        } else {
            show_view(&app, "settings", "");
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            // A second launch is how Windows hands over a clicked `mailto:` link.
            match mailto::from_args(&args) {
                Some(path) if configured(app) => open_mail_at(app, Some(path)),
                _ => show_main(app),
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(
            // A small log in the app's log folder (Help → Open log folder): a release build has
            // no console, so this is the only trace of what went wrong.
            tauri_plugin_log::Builder::new()
                .clear_targets()
                .target(tauri_plugin_log::Target::new(
                    tauri_plugin_log::TargetKind::LogDir {
                        file_name: Some("plmail-desktop".into()),
                    },
                ))
                .target(tauri_plugin_log::Target::new(
                    tauri_plugin_log::TargetKind::Stdout,
                ))
                .level(log::LevelFilter::Info)
                // Keep the libraries' chatter out of it.
                .level_for("reqwest", log::LevelFilter::Warn)
                .level_for("hyper_util", log::LevelFilter::Warn)
                .max_file_size(1_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(window_state_flags())
                .with_denylist(&["main"])
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Shared::default())
        .manage(history::Store::default())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            get_status,
            history::get_history,
            history::clear_history,
            history::open_history_mail,
            get_about,
            take_view,
            save_settings,
            check_now,
            send_test_notification,
            retry_open,
            server_is_back,
            updates::get_update_info,
            updates::install_update,
            updates::skip_update,
            updates::open_release_page,
            updates::check_updates_now,
            open_default_apps,
            close_dialog
        ])
        // Menu bar of the mail window; the tray has its own handler.
        .on_menu_event(|app, event| handle_menu(app, event.id.as_ref()))
        .on_window_event(|window, event| {
            // Closing a window keeps the notifier running in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if window.label() == "main" {
                    hide_main(window.app_handle());
                } else if let Some(mail) = window.app_handle().get_webview_window("web") {
                    hide_mail(&mail);
                }
            }
            // A window shown again has a new taskbar button, without the unread badge.
            if let WindowEvent::Focused(true) = event
                && window.label() == "web"
            {
                badge::apply(window.app_handle());
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let menu = tray_menu(&handle, lang(&handle))?;

            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip(APP_NAME)
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main(app),
                    "prefs" => show_view(app, "settings", ""),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;

            updates::spawn_auto_check(&handle);
            history::started(&handle);

            // Uninstalling takes the application off Windows' list of mail apps: put it back after
            // a reinstall, when the setting still asks for it.
            if load_settings(&handle).handle_mailto {
                offer_for_mailto(true);
            }

            // Installing a new version by hand through the "uninstall first" path deletes Windows'
            // autostart entry. Put it back when the setting says the application should start with
            // Windows. A development build leaves the installed application's entry alone.
            if !cfg!(debug_assertions) && load_settings(&handle).start_with_windows {
                let launcher = handle.autolaunch();
                if !launcher.is_enabled().unwrap_or(false) {
                    let _ = launcher.enable();
                }
            }

            if configured(&handle) {
                start(&handle);
            } else if stored_password(&handle).is_err() {
                start_when_readable(&handle);
            } else {
                show_view(&handle, "settings", "");
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_, event| {
            // Closing the last window leaves the notifier running in the tray. Quitting goes
            // through `exit`, which gives a code.
            if let RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                api.prevent_exit();
            }
        });
}
